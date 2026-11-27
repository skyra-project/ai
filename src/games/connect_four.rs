use std::cmp;

use napi::{
	bindgen_prelude::{AsyncTask, Uint8Array},
	Env, Error, Task,
};

use crate::{clamp_depth, many_eq, parse_board, parse_index, Cell, ErrorCode, Outcome, Player, Result};

pub const BOARD_WIDTH: usize = 7;
pub const BOARD_HEIGHT: usize = 6;
pub const BOARD_CELLS: usize = BOARD_WIDTH * BOARD_HEIGHT;
/// Matches the 6 plies the 2.x default of 5 searched.
pub const DEFAULT_DEPTH: i32 = 6;

const OUTCOME_HUMAN_WINS: i32 = -999_999_999;
const OUTCOME_MACHINE_WINS: i32 = 999_999_999;
const OUTCOME_DRAW: i32 = 0;

const AVAILABLE_BOTTOM: [u8; BOARD_CELLS] = [
	0b0011, 0b0011, 0b0011, 0b0011, 0b0011, 0b0011, 0b0011, //
	0b0011, 0b0011, 0b0011, 0b0011, 0b0011, 0b0011, 0b0011, //
	0b0011, 0b0011, 0b0011, 0b0011, 0b0011, 0b0011, 0b0011, //
	0b0010, 0b0010, 0b0010, 0b0010, 0b0010, 0b0010, 0b0010, //
	0b0001, 0b0001, 0b0001, 0b0001, 0b0001, 0b0001, 0b0001, //
	0b0000, 0b0000, 0b0000, 0b0000, 0b0000, 0b0000, 0b0000,
];

const AVAILABLE_HORIZONTAL: [u8; BOARD_CELLS] = [
	0b0011, 0b0111, 0b1011, 0b1111, 0b1110, 0b1101, 0b1100, //
	0b0011, 0b0111, 0b1011, 0b1111, 0b1110, 0b1101, 0b1100, //
	0b0011, 0b0111, 0b1011, 0b1111, 0b1110, 0b1101, 0b1100, //
	0b0011, 0b0111, 0b1011, 0b1111, 0b1110, 0b1101, 0b1100, //
	0b0011, 0b0111, 0b1011, 0b1111, 0b1110, 0b1101, 0b1100, //
	0b0011, 0b0111, 0b1011, 0b1111, 0b1110, 0b1101, 0b1100,
];

const AVAILABLE_DIAGONAL_TL: [u8; BOARD_CELLS] = [
	0b0011, 0b0011, 0b0011, 0b0011, 0b0010, 0b0001, 0b0000, //
	0b0011, 0b0111, 0b0111, 0b0111, 0b0110, 0b0101, 0b0100, //
	0b0011, 0b0111, 0b1011, 0b1011, 0b1010, 0b1001, 0b1000, //
	0b0010, 0b0110, 0b1010, 0b1110, 0b1110, 0b1101, 0b1100, //
	0b0001, 0b0101, 0b1001, 0b1101, 0b1101, 0b1101, 0b1100, //
	0b0000, 0b0100, 0b1000, 0b1100, 0b1100, 0b1100, 0b1100,
];

const AVAILABLE_DIAGONAL_BL: [u8; BOARD_CELLS] = [
	0b0000, 0b0100, 0b1000, 0b1100, 0b1100, 0b1100, 0b1100, //
	0b0001, 0b0101, 0b1001, 0b1101, 0b1101, 0b1101, 0b1100, //
	0b0010, 0b0110, 0b1010, 0b1110, 0b1110, 0b1101, 0b1100, //
	0b0011, 0b0111, 0b1011, 0b1011, 0b1010, 0b1001, 0b1000, //
	0b0011, 0b0111, 0b0111, 0b0111, 0b0110, 0b0101, 0b0100, //
	0b0011, 0b0011, 0b0011, 0b0011, 0b0010, 0b0001, 0b0000,
];

pub type AiCells = [Cell; BOARD_CELLS];
pub type AiRemaining = [u8; BOARD_WIDTH];

#[napi]
#[derive(Clone)]
pub struct ConnectFour {
	cells: AiCells,
	remaining: AiRemaining,
	empty: u8,
	outcome: Outcome,
}

/// Checks a series of pointer offsets to see if any overlapping groups of 4 are
/// equal.
///
/// This macro assumes `cells` is an expression resolving to an indexable
/// collection of [`Cell`]. `cell` therefore must be a `usize`, and all
/// `offset`s are assumed to be an `isize`.
///
/// Note that in debug mode, this makes assertions of `O(1.5n)` time, but it
/// does not in release mode for optimizations. It is also block-safe.
///
/// # Safety
///
/// Undefined behaviour is caused if the pointer offsets added to the origin
/// cell fall outside of the range [0,[`BOARD_CELLS`]), as this causes the
/// resulting pointers to overshoot the cell collection.
macro_rules! check_offsets {
	($cells:expr, $cell:expr, $($offset:expr),+ $(,)?) => {
		{
			if cfg!(debug_assertions) {
				use itertools::{MinMaxResult, Itertools};

				let (min, max) = match [$($offset),+].iter().minmax() {
					MinMaxResult::MinMax(a, b) => (*a, *b),
					MinMaxResult::OneElement(a) => (*a, *a),
					_ => std::hint::unreachable_unchecked(),
				};
				if ($cell as isize + min < 0) || ($cell as isize + max >= BOARD_CELLS as isize) {
					panic!("{} + [{}, {}] offsets fall outside of cell bounds [0, {}]", $cell, min, max, BOARD_CELLS)
				}
				assert_ne!($cells[$cell], Cell::Unset);
			}

			let ptr = $cells.as_ptr().add($cell);
			[$($offset),+].map(|x| *ptr.offset(x)).windows(4).any(|x| many_eq!(x[0], x[1], x[2], x[3]))
		}
	};
}

/// Makes an array of offsets based on a base offset and a multiplier.
///
/// This macro is used to generate the offsets for the various directions in the
/// Connect Four game board.
///
/// # Example
///
/// ```rust
/// let offsets = gen_offset_array!(BOARD_WIDTH + 1, 0);
/// assert_eq!(offsets, [0, 8, 16, 24, 32, 40]);
/// ```
///
/// Which is equivalent to:
///
/// ```rust
/// let offsets = [
///     0, //
///     0 + (BOARD_WIDTH + 1) * 1, // BOARD_WIDTH + 1
///     0 + (BOARD_WIDTH + 1) * 2, // BOARD_WIDTH * 2 + 2,
///     0 + (BOARD_WIDTH + 1) * 3, // BOARD_WIDTH * 3 + 3,
///     0 + (BOARD_WIDTH + 1) * 4, // BOARD_WIDTH * 4 + 4,
///     0 + (BOARD_WIDTH + 1) * 5, // BOARD_WIDTH * 5 + 5,
/// ];
/// ```
macro_rules! gen_offset_array {
	($offset:expr, $base:expr) => {
		[$base, $base + $offset * 1, $base + $offset * 2, $base + $offset * 3, $base + $offset * 4, $base + $offset * 5]
	};
}

/// Scores a window of 4 cells for `player`: open threes and twos count for
/// whoever holds them, anything else is 0.
fn evaluate_window(player: Cell, window: &[Cell]) -> i32 {
	debug_assert_ne!(player, Cell::Unset);

	let mut player_pieces = 0;
	let mut empty_pieces = 0;
	for &cell in window {
		if cell == player {
			player_pieces += 1;
		} else if cell == Cell::Unset {
			empty_pieces += 1;
		}
	}

	match (player_pieces, empty_pieces) {
		(3, 1) => 100,
		(2, 2) => 10,
		(0, 2) => -10,
		(0, 1) => -100,
		_ => 0,
	}
}

impl ConnectFour {
	fn new(cells: AiCells) -> Self {
		let remaining: [u8; BOARD_WIDTH] = unsafe {
			(0..BOARD_WIDTH)
				.map(|x| (0..BOARD_HEIGHT).take_while(|y| cells[y * BOARD_WIDTH + x] == Cell::Unset).count() as u8)
				.collect::<Vec<_>>()
				.try_into()
				.unwrap_unchecked()
		};
		let empty = remaining.iter().sum();

		let mut board = Self { cells, remaining, empty, outcome: Outcome::Continue };
		board.outcome = if (0..BOARD_CELLS).any(|i| board.cells[i] != Cell::Unset && board.status(i)) {
			Outcome::Win
		} else if board.empty == 0 {
			Outcome::Draw
		} else {
			Outcome::Continue
		};
		board
	}

	#[allow(clippy::too_many_arguments)]
	fn status_row(
		&self,
		mask: u8,
		cell: usize,
		l1: isize,
		l2: isize,
		l3: isize,
		r1: isize,
		r2: isize,
		r3: isize,
	) -> bool {
		match mask {
			// 0bxx11:
			0b0011 => unsafe { check_offsets!(self.cells, cell, 0, r1, r2, r3) },
			0b0111 => unsafe { check_offsets!(self.cells, cell, l1, 0, r1, r2, r3) },
			0b1011 => unsafe { check_offsets!(self.cells, cell, l2, l1, 0, r1, r2, r3) },
			// 0b11xx:
			0b1100 => unsafe { check_offsets!(self.cells, cell, l3, l2, l1, 0) },
			0b1101 => unsafe { check_offsets!(self.cells, cell, l3, l2, l1, 0, r1) },
			0b1110 => unsafe { check_offsets!(self.cells, cell, l3, l2, l1, 0, r1, r2) },
			0b1111 => unsafe { check_offsets!(self.cells, cell, l3, l2, l1, 0, r1, r2, r3) },

			// 0b01xx \ {0b0100, 0b0101} -> {0b0110, [0b0111]}:
			0b0110 => unsafe { check_offsets!(self.cells, cell, l1, 0, r1, r2) },
			// 0b10xx \ {0b1000} -> {0b1001, 0b1010, [0b1011]}:
			0b1001 => unsafe { check_offsets!(self.cells, cell, l2, l1, 0, r1) },
			0b1010 => unsafe { check_offsets!(self.cells, cell, l2, l1, 0, r1, r2) },
			// 0bxx01 \ {0b0001, 0b0101} -> {[0b1001], [0b1101]}:
			// 0bxx10 \ {0b0010} -> {[0b0110], [0b1010], [0b1100]}:

			// Handle all other cases:
			_ => false,
		}
	}

	fn status_vertical(&self, cell: usize) -> bool {
		const B1: isize = BOARD_WIDTH as isize;
		const B2: isize = B1 * 2;
		const B3: isize = B1 * 3;

		AVAILABLE_BOTTOM[cell] == 3 && unsafe { check_offsets!(self.cells, cell, 0, B1, B2, B3) }
	}

	fn status_horizontal(&self, cell: usize) -> bool {
		const L1: isize = -1;
		const L2: isize = L1 * 2;
		const L3: isize = L1 * 3;
		const R1: isize = 1;
		const R2: isize = R1 * 2;
		const R3: isize = R1 * 3;

		self.status_row(AVAILABLE_HORIZONTAL[cell], cell, L1, L2, L3, R1, R2, R3)
	}

	fn status_diagonal_tl(&self, cell: usize) -> bool {
		const TL1: isize = -(BOARD_WIDTH as isize) - 1;
		const TL2: isize = TL1 * 2;
		const TL3: isize = TL1 * 3;
		const BR1: isize = (BOARD_WIDTH as isize) + 1;
		const BR2: isize = BR1 * 2;
		const BR3: isize = BR1 * 3;

		self.status_row(AVAILABLE_DIAGONAL_TL[cell], cell, TL1, TL2, TL3, BR1, BR2, BR3)
	}

	fn status_diagonal_bl(&self, cell: usize) -> bool {
		const BL1: isize = (BOARD_WIDTH as isize) - 1;
		const BL2: isize = BL1 * 2;
		const BL3: isize = BL1 * 3;
		const TR1: isize = -(BOARD_WIDTH as isize) + 1;
		const TR2: isize = TR1 * 2;
		const TR3: isize = TR1 * 3;

		self.status_row(AVAILABLE_DIAGONAL_BL[cell], cell, BL1, BL2, BL3, TR1, TR2, TR3)
	}

	fn status(&self, last_cell_offset: usize) -> bool {
		debug_assert!(last_cell_offset < BOARD_CELLS);
		debug_assert!(self.cells[last_cell_offset] != Cell::Unset);

		self.status_vertical(last_cell_offset)
			|| self.status_horizontal(last_cell_offset)
			|| self.status_diagonal_bl(last_cell_offset)
			|| self.status_diagonal_tl(last_cell_offset)
	}

	fn available(&self, column: usize) -> bool {
		debug_assert!(column < BOARD_WIDTH);

		self.remaining[column] > 0
	}

	fn piece_offset(&self, column: usize) -> usize {
		debug_assert!(self.available(column));

		((self.remaining[column] as usize - 1) * BOARD_WIDTH) + column
	}

	fn add(&mut self, column: usize, offset: usize, player: Cell) {
		debug_assert!(self.available(column));
		debug_assert!(offset < BOARD_CELLS);
		debug_assert!(self.cells[offset] == Cell::Unset);

		self.remaining[column] -= 1;
		self.cells[offset] = player;
		self.empty -= 1;
	}

	fn remove(&mut self, column: usize, offset: usize) {
		debug_assert!(column < BOARD_WIDTH);
		debug_assert!(self.remaining[column] != BOARD_HEIGHT as u8);
		debug_assert!(offset < BOARD_CELLS);
		debug_assert!(self.cells[offset] != Cell::Unset);

		self.remaining[column] += 1;
		self.cells[offset] = Cell::Unset;
		self.empty += 1;
	}

	#[inline(always)]
	fn sum_windows(&self, player: Cell, index: usize, offsets: &[usize], amount: usize) -> i32 {
		debug_assert!(amount <= offsets.len());

		let mut line = [Cell::Unset; BOARD_WIDTH];
		for x in 0..amount {
			line[x] = unsafe { *self.cells.get_unchecked(index + offsets[x]) };
		}

		line[..amount].windows(4).map(|window| evaluate_window(player, window)).sum()
	}

	fn score_position_center_column(&self, player: Cell) -> i32 {
		const OFFSETS: [usize; BOARD_HEIGHT] = gen_offset_array!(BOARD_WIDTH, 3);

		let mut score = 0;
		for &index in &OFFSETS {
			if unsafe { self.cells.get_unchecked(index).eq(&player) } {
				score += 3;
			}
		}

		score
	}

	fn score_position_horizontal(&self, player: Cell) -> i32 {
		const POSITIONS: [usize; BOARD_HEIGHT] = gen_offset_array!(BOARD_WIDTH, 0);
		const OFFSETS: [usize; BOARD_WIDTH] = [0, 1, 2, 3, 4, 5, 6];

		let mut score = 0;
		for &row in &POSITIONS {
			score += self.sum_windows(player, row, &OFFSETS, 7);
		}

		score
	}

	fn score_position_vertical(&self, player: Cell) -> i32 {
		const OFFSETS: [usize; BOARD_HEIGHT] = gen_offset_array!(BOARD_WIDTH, 0);

		let mut score = 0;
		for column in 0..BOARD_WIDTH {
			score += self.sum_windows(player, column, &OFFSETS, 6);
		}

		score
	}

	fn score_position_diagonal_tl(&self, player: Cell) -> i32 {
		const OFFSETS: [usize; BOARD_HEIGHT] = gen_offset_array!(BOARD_WIDTH + 1, 0);

		let mut score = 0;

		// Calculate the score for 6-long diagonals:
		// X Y _ _ _ _ _ (0..7)
		// _ X Y _ _ _ _ (7..14)
		// _ _ X Y _ _ _ (14..21)
		// _ _ _ X Y _ _ (21..28)
		// _ _ _ _ X Y _ (28..35)
		// _ _ _ _ _ X Y (35..42)
		for index in [0, 1] {
			score += self.sum_windows(player, index, &OFFSETS, 6);
		}

		// Calculate the score for 5-long diagonals:
		// _ _ X _ _ _ _ (0..7)
		// Y _ _ X _ _ _ (7..14)
		// _ Y _ _ X _ _ (14..21)
		// _ _ Y _ _ X _ (21..28)
		// _ _ _ Y _ _ X (28..35)
		// _ _ _ _ Y _ _ (35..42)
		for index in [2, 7] {
			score += self.sum_windows(player, index, &OFFSETS, 5);
		}

		// Calculate the score for 4-long diagonals:
		// _ _ _ X _ _ _ (0..7)
		// _ _ _ _ X _ _ (7..14)
		// Y _ _ _ _ X _ (14..21)
		// _ Y _ _ _ _ X (21..28)
		// _ _ Y _ _ _ _ (28..35)
		// _ _ _ Y _ _ _ (35..42)
		for index in [3, 14] {
			score += self.sum_windows(player, index, &OFFSETS, 4);
		}

		// We don't need to calculate the score for 3-long diagonals, as they are
		// never going to be able to produce a winning move.

		score
	}

	fn score_position_diagonal_tr(&self, player: Cell) -> i32 {
		const OFFSETS: [usize; BOARD_HEIGHT] = gen_offset_array!(BOARD_WIDTH - 1, 0);
		let mut score = 0;

		// Calculate the score for 6-long diagonals:
		// _ _ _ _ _ X Y (0..7)
		// _ _ _ _ X Y _ (7..14)
		// _ _ _ X Y _ _ (14..21)
		// _ _ X Y _ _ _ (21..28)
		// _ X Y _ _ _ _ (28..35)
		// X Y _ _ _ _ _ (35..42)
		for index in [5, 6] {
			score += self.sum_windows(player, index, &OFFSETS, 6);
		}

		// Calculate the score for 5-long diagonals:
		// _ _ _ _ X _ _ (0..7)
		// _ _ _ X _ _ Y (7..14)
		// _ _ X _ _ Y _ (14..21)
		// _ X _ _ Y _ _ (21..28)
		// X _ _ Y _ _ _ (28..35)
		// _ _ Y _ _ _ _ (35..42)
		for index in [4, 13] {
			score += self.sum_windows(player, index, &OFFSETS, 5);
		}

		// Calculate the score for 4-long diagonals:
		// _ _ _ X _ _ _ (0..7)
		// _ _ X _ _ _ _ (7..14)
		// _ X _ _ _ _ Y (14..21)
		// X _ _ _ _ Y _ (21..28)
		// _ _ _ _ Y _ _ (28..35)
		// _ _ _ Y _ _ _ (35..42)
		for index in [3, 20] {
			score += self.sum_windows(player, index, &OFFSETS, 4);
		}

		score
	}

	fn score_position(&self, player: Cell) -> i32 {
		self.score_position_center_column(player)
			+ self.score_position_horizontal(player)
			+ self.score_position_vertical(player)
			+ self.score_position_diagonal_tl(player)
			+ self.score_position_diagonal_tr(player)
	}

	/// Minimum is `Cell::Human`
	fn min(&mut self, last_cell_offset: usize, remaining: u8, alpha: i32, beta: i32) -> i32 {
		if self.status(last_cell_offset) {
			return OUTCOME_MACHINE_WINS;
		}

		if self.empty == 0 {
			return OUTCOME_DRAW;
		}

		if remaining == 0 {
			return self.score_position(Cell::Machine);
		}

		// Possible values for min_v are:
		// -1 - win
		//  0 - a tie
		//  1 - loss
		//
		// We're initially setting it to 2 as worse than the worst case:
		let mut min_v = i32::MAX;
		let mut local_beta = beta;

		for c in 0..BOARD_WIDTH {
			if !self.available(c) {
				continue;
			}

			let offset = self.piece_offset(c);

			// On the empty field player Human makes a move and calls Max
			// That's one branch of the game tree:
			self.add(c, offset, Cell::Human);

			let m = self.max(offset, remaining - 1, alpha, local_beta);

			// Setting back the field to empty:
			self.remove(c, offset);

			// Fixing the min_v value if needed:
			if m < min_v {
				min_v = m;

				local_beta = cmp::min(local_beta, min_v);
				if alpha >= local_beta {
					break;
				}
			}
		}

		min_v
	}

	/// Maximum is `Cell::Machine`
	fn max(&mut self, last_cell_offset: usize, remaining: u8, alpha: i32, beta: i32) -> i32 {
		if self.status(last_cell_offset) {
			return OUTCOME_HUMAN_WINS;
		}

		if self.empty == 0 {
			return OUTCOME_DRAW;
		}

		if remaining == 0 {
			return self.score_position(Cell::Machine);
		}

		// Possible values for max_v are:
		// -1 - loss
		//  0 - a tie
		//  1 - win
		//
		// We're initially setting it to -2 as worse than the worst case:
		let mut max_v = i32::MIN;
		let mut local_alpha = alpha;

		for c in 0..BOARD_WIDTH {
			if !self.available(c) {
				continue;
			}

			let offset = self.piece_offset(c);

			// On the empty field player Machine makes a move and calls Min
			// That's one branch of the game tree:
			self.add(c, offset, Cell::Machine);

			let m = self.min(offset, remaining - 1, local_alpha, beta);

			// Setting back the field to empty:
			self.remove(c, offset);

			// Fixing the max_v value if needed:
			if m > max_v {
				max_v = m;

				local_alpha = cmp::max(local_alpha, max_v);
				if local_alpha >= beta {
					break;
				}
			}
		}

		max_v
	}

	fn max_top(&mut self, remaining: u8) -> Option<usize> {
		if remaining == 0 {
			return None;
		}

		const DEFAULT_ALPHA: i32 = i32::MIN;
		const DEFAULT_BETA: i32 = i32::MAX;

		let mut max_v = i32::MIN;
		let mut column = None;
		for c in 0..BOARD_WIDTH {
			if !self.available(c) {
				continue;
			}

			let offset = self.piece_offset(c);

			// On the empty field player Machine makes a move and calls Min
			// That's one branch of the game tree:
			self.add(c, offset, Cell::Machine);

			let points = self.min(offset, remaining - 1, DEFAULT_ALPHA, DEFAULT_BETA);

			// Setting back the field to empty:
			self.remove(c, offset);

			if points > max_v {
				max_v = points;
				column = Some(c);
			}
		}

		column
	}

	fn get_best_move(&mut self, maximum_depth: u8) -> Option<usize> {
		// If remaining is 42, then the board is empty.
		//
		// Strategically speaking, the middle position in ConnectFour is always the
		// best, and very often a winner move. The algorithm will always pick this.
		//
		// We have this board:
		// 00 01 02 03 04 05 06
		// 07 08 09 10 11 12 13
		// 14 15 16 17 18 19 20
		// 21 22 23 24 25 26 27
		// 28 29 30 31 32 33 34
		// 35 36 37 38 39 40 41
		//
		// The center is 4, therefore, we return this number.
		//
		// Hardcoding this is useful, on an empty board, there are 4,531,985,219,092
		// possibilities.
		if self.empty == 42 {
			Some(3)
		} else {
			// Process the best move for the AI.
			self.max_top(cmp::min(self.empty, maximum_depth))
		}
	}

	fn best_move(&mut self, depth: Option<i32>) -> Option<u32> {
		if self.outcome != Outcome::Continue {
			return None;
		}

		self.get_best_move(clamp_depth(depth, DEFAULT_DEPTH, BOARD_CELLS)).map(|column| column as u32)
	}
}

#[napi]
impl ConnectFour {
	/// Creates a game from a 42-byte board, row by row from the top
	/// (`board[column + row * 7]`): 0 is empty, 1 the human and 2 the machine.
	/// Defaults to an empty board.
	///
	/// Throws `ERR_INVALID_BOARD`.
	#[napi(constructor)]
	pub fn js_new(board: Option<Uint8Array>) -> Result<Self> {
		match board {
			Some(board) => Ok(Self::new(parse_board(&board)?)),
			None => Ok(Self::new([Cell::Unset; BOARD_CELLS])),
		}
	}

	/// The board, in the constructor's format.
	#[napi(getter = board)]
	pub fn js_get_board(&self) -> Uint8Array {
		Uint8Array::new(self.cells.map(|v| v as u8).to_vec())
	}

	/// Whether someone has won, the board is full, or play goes on.
	#[napi(getter = status)]
	pub fn js_status(&self) -> Outcome {
		self.outcome
	}

	/// Whether `column` (0-6) has room for a piece.
	///
	/// Throws `ERR_OUT_OF_RANGE`.
	#[napi(js_name = "available")]
	pub fn js_available(&self, column: i32) -> Result<bool> {
		Ok(self.available(parse_index("column", column, BOARD_WIDTH)?))
	}

	/// Drops `player`'s piece into `column` (0-6) and returns the new status.
	///
	/// Throws `ERR_OUT_OF_RANGE`, `ERR_GAME_OVER`, or `ERR_OCCUPIED` when the
	/// column is full.
	#[napi(js_name = "add")]
	pub fn js_add(&mut self, column: i32, player: Player) -> Result<Outcome> {
		let column = parse_index("column", column, BOARD_WIDTH)?;
		if self.outcome != Outcome::Continue {
			return Err(Error::new(ErrorCode::GameOver, "the game is over"));
		}
		if !self.available(column) {
			return Err(Error::new(ErrorCode::Occupied, format!("column {column} is full")));
		}

		let offset = self.piece_offset(column);
		self.add(column, offset, player.into());
		self.outcome = if self.status(offset) {
			Outcome::Win
		} else if self.empty == 0 {
			Outcome::Draw
		} else {
			Outcome::Continue
		};
		Ok(self.outcome)
	}

	/// The machine's best column, searching `depth` plies (default 6, clamped
	/// to 1-42), or `null` once the game is over.
	#[napi(js_name = "getBestMove")]
	pub fn js_get_best_move(&self, depth: Option<i32>) -> Option<u32> {
		self.clone().best_move(depth)
	}

	/// `getBestMove` on the libuv thread pool, for searches too slow to run on
	/// the event loop. `add` throws until the promise settles.
	#[napi(js_name = "getBestMoveAsync", ts_return_type = "Promise<number | null>")]
	pub fn js_get_best_move_async(&self, depth: Option<i32>) -> AsyncTask<ConnectFourBestMove> {
		AsyncTask::new(ConnectFourBestMove { board: self.clone(), depth })
	}
}

pub struct ConnectFourBestMove {
	board: ConnectFour,
	depth: Option<i32>,
}

#[napi]
impl Task for ConnectFourBestMove {
	type Output = Option<u32>;
	type JsValue = Option<u32>;

	fn compute(&mut self) -> napi::Result<Self::Output> {
		Ok(self.board.best_move(self.depth))
	}

	fn resolve(&mut self, _: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
		Ok(output)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::many_eq;

	#[test]
	fn test_compare_same() {
		assert!(many_eq!(Cell::Human, Cell::Human, Cell::Human, Cell::Human));
	}

	macro_rules! compare_different {
		($($name:ident: $value:expr,)*) => {
		$(
			#[test]
			fn $name() {
				let (a, b, c, d) = $value;
				assert!(!many_eq!(a, b, c, d));
			}
		)*
		}
	}

	compare_different! {
		test_compare_one_a_different: (Cell::Machine, Cell::Human, Cell::Human, Cell::Human),
		test_compare_one_b_different: (Cell::Human, Cell::Machine, Cell::Human, Cell::Human),
		test_compare_one_c_different: (Cell::Human, Cell::Human, Cell::Machine, Cell::Human),
		test_compare_one_d_different: (Cell::Human, Cell::Human, Cell::Human, Cell::Machine),
	}

	macro_rules! create_cells {
		() => ([Cell::Unset; 42]);
		($($index:expr $(, $tail:expr)*)*) => ($({
			let mut tmp = create_cells!($($tail),*);
			tmp[$index] = Cell::Human;
			tmp
		})*);
	}

	mod new {
		use super::*;

		#[test]
		fn test_empty() {
			let cells = create_cells!();
			let remaining: AiRemaining = [6; 7];
			let board = ConnectFour::new(cells);

			assert_eq!(board.cells, cells);
			assert_eq!(board.remaining, remaining);
		}

		#[test]
		fn test_row_filled() {
			let cells = create_cells!(35, 36, 37, 38, 39, 40, 41);
			let remaining: AiRemaining = [5; 7];
			let board = ConnectFour::new(cells);

			assert_eq!(board.cells, cells);
			assert_eq!(board.remaining, remaining);
		}

		#[test]
		fn test_column_filled() {
			let cells = create_cells!(0, 7, 14, 21, 28, 35);
			let remaining: AiRemaining = [0, 6, 6, 6, 6, 6, 6];
			let board = ConnectFour::new(cells);

			assert_eq!(board.cells, cells);
			assert_eq!(board.remaining, remaining);
		}
	}

	mod check_4 {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $last_column:expr, $offsets:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let board = ConnectFour::new($cells);

					unsafe {
						check_offsets!(board.cells, $last_column, $offsets.0, $offsets.1, $offsets.2, $offsets.3);
					}
				}
			)*);
		}

		test_panic! {
			test_out_of_range_under: [create_cells!(0, 2, 3, 4), 0, (-1, 0, 1, 2)],
			test_out_of_range_over: [create_cells!(38, 39, 40, 41), 39, (0, 1, 2, 3)],
			test_invalid_offset: [create_cells!(0, 2), 1, (-1, 0, 1, 2)],
		}

		#[test]
		fn test_fails() {
			let board = ConnectFour::new(create_cells!(0, 2, 3, 4));

			unsafe {
				assert!(!check_offsets!(board.cells, 0, 0, 1, 2, 3));
			}
		}

		macro_rules! test_true {
			($($name:ident: [$last_column:expr, $offsets:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = ConnectFour::new(create_cells!(0, 1, 2, 3, 4));

					unsafe {
						assert!(check_offsets!(board.cells, $last_column, $offsets.0, $offsets.1, $offsets.2, $offsets.3));
					}
				}
			)*);
		}

		test_true! {
			test_match_offset_0: [0, (0, 1, 2, 3)],
			test_match_offset_1: [1, (-1, 0, 1, 2)],
			test_match_offset_2: [2, (-2, -1, 0, 1)],
			test_match_offset_3: [3, (-3, -2, -1, 0)],
		}
	}

	mod check_5 {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $last_column:expr, $offsets:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let board = ConnectFour::new($cells);

					unsafe {
						check_offsets!(board.cells, $last_column, $offsets.0, $offsets.1, $offsets.2, $offsets.3, $offsets.4);
					}
				}
			)*);
		}

		test_panic! {
			test_out_of_range_under: [create_cells!(0, 2, 3, 4), 0, (-1, 0, 1, 2, 3)],
			test_out_of_range_over: [create_cells!(38, 39, 40, 41), 39, (-1, 0, 1, 2, 3)],
			test_invalid_offset: [create_cells!(0, 2, 3, 4, 5), 1, (-1, 0, 1, 2, 3)],
		}

		#[test]
		fn test_fails() {
			let board = ConnectFour::new(create_cells!(0, 2, 3, 4));

			unsafe {
				assert!(!check_offsets!(board.cells, 2, -1, 0, 1, 2, 3));
			}
		}

		macro_rules! test_true {
			($($name:ident: [$last_column:expr, $offsets:expr],)*) => {
			$(
				#[test]
				fn $name() {
					let board = ConnectFour::new(create_cells!(0, 1, 2, 3));

					unsafe {
						assert!(check_offsets!(board.cells, $last_column, $offsets.0, $offsets.1, $offsets.2, $offsets.3, $offsets.4));
					}
				}
			)*
			}
		}

		test_true! {
			// test_match_offset_0 is omitted because horizontal offset would go beyond [0, 3]
			test_match_offset_1: [1, (-1, 0, 1, 2, 3)],
			test_match_offset_2: [2, (-2, -1, 0, 1, 2)],
			test_match_offset_3: [3, (-3, -2, -1, 0, 1)],
		}
	}

	mod check_6 {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $last_column:expr, $offsets:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let board = ConnectFour::new($cells);

					unsafe {
						check_offsets!(board.cells, $last_column, $offsets.0, $offsets.1, $offsets.2, $offsets.3, $offsets.4, $offsets.5);
					}
				}
			)*);
		}

		test_panic! {
			test_out_of_range_under: [create_cells!(0, 2, 3, 4), 0, (-2, -1, 0, 1, 2, 3)],
			test_out_of_range_over: [create_cells!(38, 39, 40, 41), 39, (-2, -1, 0, 1, 2, 3)],
			test_invalid_offset: [create_cells!(0, 2, 3, 4, 5), 1, (-2, -1, 0, 1, 2, 3)],
		}

		#[test]
		fn test_fails() {
			let board = ConnectFour::new(create_cells!(0, 2, 3, 4));

			unsafe {
				assert!(!check_offsets!(board.cells, 2, -2, -1, 0, 1, 2, 3));
			}
		}

		macro_rules! test_true {
			($($name:ident: [$last_column:expr, $offsets:expr],)*) => {
			$(
				#[test]
				fn $name() {
					let board = ConnectFour::new(create_cells!(0, 1, 2, 3, 4));

					unsafe {
						assert!(check_offsets!(board.cells, $last_column, $offsets.0, $offsets.1, $offsets.2, $offsets.3, $offsets.4, $offsets.5));
					}
				}
			)*
			}
		}

		test_true! {
			// test_match_offset_0-1 is omitted because horizontal offset would go beyond [0, 3]
			test_match_offset_2: [2, (-2, -1, 0, 1, 2, 3)],
			test_match_offset_3: [3, (-3, -2, -1, 0, 1, 2)],
			test_match_offset_4: [4, (-3, -2, -1, 0, 1, 2)],
		}
	}

	mod check_7 {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $cell:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let board = ConnectFour::new($cells);

					unsafe {
						check_offsets!(board.cells, $cell, -3, -2, -1, 0, 1, 2, 3);
					}
				}
			)*);
		}

		test_panic! {
			test_out_of_range_under: [create_cells!(0, 2, 3, 4), 0],
			test_out_of_range_over: [create_cells!(38, 39, 40, 41), 39],
			test_invalid_offset: [create_cells!(0, 2, 3, 4, 5), 1],
		}

		#[test]
		fn test_fails() {
			let board = ConnectFour::new(create_cells!(0, 2, 3, 4));

			unsafe {
				assert!(!check_offsets!(board.cells, 3, -3, -2, -1, 0, 1, 2, 3));
			}
		}

		macro_rules! test_true {
			($($name:ident: [$last_column:expr],)*) => {
			$(
				#[test]
				fn $name() {
					let board = ConnectFour::new(create_cells!(0, 1, 2, 3, 4));

					unsafe {
						assert!(check_offsets!(board.cells, $last_column, -3, -2, -1, 0, 1, 2, 3));
					}
				}
			)*
			}
		}

		test_true! {
			// The only horizontal row with 3 cells in each side is the middle, 3
			test_match_offset_3: [3],
		}
	}

	mod status {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let board = ConnectFour::new($cells);
					board.status($last_cell_offset);
				}
			)*);
		}

		test_panic! {
			test_out_of_range_over: [create_cells!(), 42],
			test_invalid_offset: [create_cells!(0, 2), 1],
		}

		macro_rules! test_false {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = ConnectFour::new($cells);
					assert!(!board.status($last_cell_offset));
				}
			)*);
		}

		test_false! {
			test_fail_horizontal_0: [create_cells!(0, 1, 3, 4), 0],
			test_fail_horizontal_1: [create_cells!(1, 2, 3), 1],
			test_fail_horizontal_2: [create_cells!(2), 2],
			test_fail_horizontal_3: [create_cells!(3), 3],
			test_fail_vertical_0: [create_cells!(21), 21],
			test_fail_vertical_1: [create_cells!(21, 28), 21],
			test_fail_vertical_2: [create_cells!(21, 28, 35), 28],
			test_fail_vertical_3: [create_cells!(37, 40), 40],
			test_fail_tl_br_0: [create_cells!(0, 8, 24), 0],
			test_fail_tl_br_1: [create_cells!(0, 8, 16), 8],
			test_fail_tl_br_2: [create_cells!(8, 16, 24), 16],
			test_fail_bl_tr_0: [create_cells!(21), 21],
			test_fail_bl_tr_1: [create_cells!(21, 15, 3), 21],
			test_fail_bl_tr_2: [create_cells!(21, 9, 3), 21],
		}

		macro_rules! test_true {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = ConnectFour::new($cells);
					assert!(board.status($last_cell_offset));
				}
			)*);
		}

		test_true! {
			test_pass_horizontal_offset_0: [create_cells!(0, 1, 2, 3), 0],
			test_pass_horizontal_offset_1: [create_cells!(0, 1, 2, 3), 1],
			test_pass_horizontal_offset_2: [create_cells!(0, 1, 2, 3), 2],
			test_pass_horizontal_offset_3: [create_cells!(0, 1, 2, 3), 3],
			test_pass_vertical_offset_0: [create_cells!(0, 7, 14, 21), 0],
			test_pass_vertical_offset_1: [create_cells!(7, 14, 21, 28), 7],
			test_pass_vertical_offset_2: [create_cells!(14, 21, 28, 35), 14],
			test_pass_tl_br_offset_0: [create_cells!(0, 8, 16, 24), 0],
			test_pass_tl_br_offset_1: [create_cells!(0, 8, 16, 24), 8],
			test_pass_tl_br_offset_2: [create_cells!(0, 8, 16, 24), 16],
			test_pass_tl_br_offset_3: [create_cells!(0, 8, 16, 24), 24],
			test_pass_bl_tr_offset_0: [create_cells!(21, 15, 9, 3), 21],
			test_pass_bl_tr_offset_1: [create_cells!(21, 15, 9, 3), 15],
			test_pass_bl_tr_offset_2: [create_cells!(21, 15, 9, 3), 9],
			test_pass_bl_tr_offset_3: [create_cells!(21, 15, 9, 3), 3],
		}
	}

	mod available {
		use super::super::*;

		#[test]
		#[should_panic]
		fn test_out_of_range_over() {
			let board = ConnectFour::new(create_cells!());
			board.available(7);
		}

		#[test]
		fn test_0() {
			let board = ConnectFour::new(create_cells!(0, 7, 14, 21, 28, 35));
			assert!(!board.available(0));
		}

		macro_rules! test_true {
			($($name:ident: $cells:expr,)*) => {
			$(
				#[test]
				fn $name() {
					let board = ConnectFour::new($cells);
					assert!(board.available(0));
				}
			)*
			}
		}

		test_true! {
			test_1: create_cells!(7, 14, 21, 28, 35),
			test_2: create_cells!(14, 21, 28, 35),
			test_3: create_cells!(21, 28, 35),
			test_4: create_cells!(28, 35),
			test_5: create_cells!(35),
			test_6: create_cells!(),
		}
	}

	mod piece_offset {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $column:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let board = ConnectFour::new($cells);
					board.piece_offset($column);
				}
			)*);
		}

		test_panic! {
			test_column_offset_overflow: [create_cells!(0, 7, 14, 21, 28, 35), 0],
			test_invalid_offset: [create_cells!(), 7],
		}

		macro_rules! gen_test {
			($($name:ident: [$cells:expr, $offset:expr],)*) => {
			$(
				#[test]
				fn $name() {
					let board = ConnectFour::new($cells);
					assert_eq!(board.piece_offset(0), $offset);
				}
			)*
			}
		}

		gen_test! {
			// test_0: omitted because out-of-range
			test_1: [create_cells!(7, 14, 21, 28, 35), 0],
			test_2: [create_cells!(14, 21, 28, 35), 7],
			test_3: [create_cells!(21, 28, 35), 14],
			test_4: [create_cells!(28, 35), 21],
			test_5: [create_cells!(35), 28],
			test_6: [create_cells!(), 35],
		}
	}

	mod add {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $column:expr, $offset:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					board.add($column, $offset, Cell::Human);
				}
			)*);
		}

		test_panic! {
			test_column_out_of_range: [create_cells!(), 7, 7],
			test_column_full: [create_cells!(0, 7, 14, 21, 28, 35), 0, 0],
			test_offset_out_of_range: [create_cells!(), 0, 42],
			test_already_set: [create_cells!(0), 0, 0],
			test_0: [create_cells!(0, 7, 14, 21, 28, 35), 0, 0],
		}

		macro_rules! gen_test {
			($($name:ident: [$cells:expr, $offset:expr],)*) => {
			$(
				#[test]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					board.add(0, $offset, Cell::Human);

					assert_eq!(board.cells[$offset], Cell::Human);
				}
			)*
			}
		}

		gen_test! {
			test_1: [create_cells!(7, 14, 21, 28, 35), 0],
			test_2: [create_cells!(14, 21, 28, 35), 7],
			test_3: [create_cells!(21, 28, 35), 14],
			test_4: [create_cells!(28, 35), 21],
			test_5: [create_cells!(35), 28],
			test_6: [create_cells!(), 35],
		}
	}

	mod remove {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $column:expr, $offset:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					board.remove($column, $offset);
				}
			)*);
		}

		test_panic! {
			test_column_out_of_range: [create_cells!(), 7, 7],
			test_column_empty: [create_cells!(), 0, 35],
			test_offset_out_of_range: [create_cells!(0), 0, 42],
			test_already_unset: [create_cells!(35), 0, 0],
		}

		macro_rules! gen_test {
			($($name:ident: [$cells:expr, $offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					board.remove(0, $offset);

					assert_eq!(board.cells[$offset], Cell::Unset);
				}
			)*);
		}

		gen_test! {
			test_0: [create_cells!(0, 7, 14, 21, 28, 35), 0],
			test_1: [create_cells!(7, 14, 21, 28, 35), 7],
			test_2: [create_cells!(14, 21, 28, 35), 14],
			test_3: [create_cells!(21, 28, 35), 21],
			test_4: [create_cells!(28, 35), 28],
			test_5: [create_cells!(35), 35],
		}
	}

	macro_rules! gen_score_test {
		($score:ident $($name:ident: [$cells:expr, $outcome:expr],)*) => ($(
			#[test]
			fn $name() {
				let board = ConnectFour::new($cells);
				let score = board.$score(Cell::Human);
				assert_eq!(score, $outcome);
			}
		)*);
	}

	mod score_position_center_column {
		use super::super::*;

		gen_score_test! {
			score_position_center_column

			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ _ _ _ _ _ _ (35..42)
			test_empty_board: [create_cells!(), 0],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ H H H _ _ _ (35..42)
			test_human_one: [create_cells!(36, 37, 38), 3],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ H _ _ _ (28..35)
			// _ H H H _ _ _ (35..42)
			test_human_two: [create_cells!(31, 36, 37, 38), 6],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ H _ _ _ (21..28)
			// _ _ _ H _ _ _ (28..35)
			// _ H H H _ _ _ (35..42)
			test_human_three: [create_cells!(24, 31, 36, 37, 38), 9],
		}
	}

	mod score_position_horizontal {
		use super::super::*;

		gen_score_test! {
			score_position_horizontal

			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ _ _ _ _ _ _ (35..42)
			test_empty_board: [create_cells!(), 0],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ _ _ H _ _ _ (35..42)
			test_human_one: [create_cells!(38), 0],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ _ H H _ _ _ (35..42)
			test_human_two: [create_cells!(37, 38), 30],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ H H H _ _ _ (35..42)
			test_human_three: [create_cells!(36, 37, 38), 210],
		}
	}

	mod score_position_vertical {
		use super::super::*;

		gen_score_test! {
			score_position_vertical

			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ _ _ _ _ _ _ (35..42)
			test_empty_board: [create_cells!(), 0],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// _ _ _ H _ _ _ (35..42)
			test_human_one: [create_cells!(38), 0],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ H _ _ _ _ (28..35)
			// _ _ H _ _ _ _ (35..42)
			test_human_two: [create_cells!(30, 37), 10],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ H _ _ _ _ (21..28)
			// _ _ H _ _ _ _ (28..35)
			// _ _ H _ _ _ _ (35..42)
			test_human_three: [create_cells!(23, 30, 37), 110],
		}
	}

	mod min {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $offset:expr, $remaining:expr, $alpha:expr, $beta:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					board.min($offset, $remaining, $alpha, $beta);
				}
			)*);
		}

		test_panic! {
			test_out_of_range_over: [create_cells!(), 42, 42, 0, 0],
			test_invalid_offset: [create_cells!(0), 1, 1, 0, 0],
		}

		macro_rules! gen_test {
			($($name:ident: [$cells:expr, $outcome:expr, $offset:expr, $remaining:expr, $alpha:expr, $beta:expr],)*) => ($(
				#[test]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					let min = board.min($offset, $remaining, $alpha, $beta);

					assert_eq!(min, $outcome);
				}
			)*);
		}

		gen_test! {
			test_machine_wins: [create_cells!(0, 1, 2, 3), OUTCOME_MACHINE_WINS, 0, 42, 0, 0],
			test_draw: [create_cells!(0), 0, 0, 0, 0, 0],
		}
	}

	mod max {
		use super::super::*;

		macro_rules! test_panic {
			($($name:ident: [$cells:expr, $offset:expr, $remaining:expr, $alpha:expr, $beta:expr],)*) => ($(
				#[test]
				#[should_panic]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					board.max($offset, $remaining, $alpha, $beta);
				}
			)*);
		}

		test_panic! {
			test_out_of_range_over: [create_cells!(), 42, 42, 0, 0],
			test_invalid_offset: [create_cells!(0), 1, 1, 0, 0],
		}

		macro_rules! gen_test {
			($($name:ident: [$cells:expr, $outcome:expr, $offset:expr, $remaining:expr, $alpha:expr, $beta:expr],)*) => ($(
				#[test]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					let max = board.max($offset, $remaining, $alpha, $beta);

					assert_eq!(max, $outcome);
				}
			)*);
		}

		gen_test! {
			test_human_wins: [create_cells!(0, 1, 2, 3), OUTCOME_HUMAN_WINS, 0, 42, 0, 0],
		}
	}

	fn create_board(human: &[usize], machine: &[usize]) -> AiCells {
		let mut cells = create_cells!();
		for &i in human {
			cells[i] = Cell::Human;
		}
		for &i in machine {
			cells[i] = Cell::Machine;
		}
		cells
	}

	/// A full board with no four in a row:
	///
	/// H H M M H H M (0..7)
	/// M M H H M M H (7..14)
	/// H H M M H H M (14..21)
	/// M M H H M M H (21..28)
	/// H H M M H H M (28..35)
	/// M M H H M M H (35..42)
	fn draw_board() -> AiCells {
		let mut cells = create_cells!();
		for (i, cell) in cells.iter_mut().enumerate() {
			let (row, column) = (i / BOARD_WIDTH, i % BOARD_WIDTH);
			*cell = if (column / 2 + row) % 2 == 0 { Cell::Human } else { Cell::Machine };
		}
		cells
	}

	mod leaf {
		use super::{super::*, create_board, draw_board};

		// _ _ _ _ _ _ _ (0..7)
		// _ _ _ _ _ _ _ (7..14)
		// _ _ _ _ _ _ _ (14..21)
		// _ _ _ _ _ _ _ (21..28)
		// _ _ _ _ _ _ _ (28..35)
		// _ M M M _ _ H (35..42)
		#[test]
		fn test_min_scores_for_machine() {
			let mut board = ConnectFour::new(create_board(&[41], &[36, 37, 38]));
			assert!(board.min(38, 0, i32::MIN, i32::MAX) > 0);
		}

		// _ _ _ _ _ _ _ (0..7)
		// _ _ _ _ _ _ _ (7..14)
		// _ _ _ _ _ _ _ (14..21)
		// _ _ _ _ _ _ _ (21..28)
		// _ _ _ _ _ _ _ (28..35)
		// _ H H H _ _ M (35..42)
		#[test]
		fn test_max_scores_for_machine() {
			let mut board = ConnectFour::new(create_board(&[36, 37, 38], &[41]));
			assert!(board.max(38, 0, i32::MIN, i32::MAX) < 0);
		}

		#[test]
		fn test_full_board_is_draw() {
			let mut board = ConnectFour::new(draw_board());
			assert_eq!(board.max(0, 3, i32::MIN, i32::MAX), OUTCOME_DRAW);
			assert_eq!(board.min(2, 3, i32::MIN, i32::MAX), OUTCOME_DRAW);
		}
	}

	mod js_add {
		use super::{super::*, create_board, draw_board};

		#[test]
		fn test_drops_to_the_bottom() {
			let mut board = ConnectFour::new(create_cells!());
			assert_eq!(board.js_add(0, Player::Human).unwrap(), Outcome::Continue);
			assert_eq!(board.cells[35], Cell::Human);
			assert_eq!(board.empty, 41);
		}

		#[test]
		fn test_full_column() {
			let mut board = ConnectFour::new(create_board(&[0, 14, 28], &[7, 21, 35]));
			assert_eq!(board.js_add(0, Player::Machine).unwrap_err().status, ErrorCode::Occupied);
		}

		#[test]
		fn test_out_of_range() {
			let mut board = ConnectFour::new(create_cells!());
			assert_eq!(board.js_add(7, Player::Human).unwrap_err().status, ErrorCode::OutOfRange);
			assert_eq!(board.js_add(-1, Player::Human).unwrap_err().status, ErrorCode::OutOfRange);
		}

		#[test]
		fn test_win_ends_the_game() {
			let mut board = ConnectFour::new(create_cells!(35, 36, 37));
			assert_eq!(board.js_add(3, Player::Human).unwrap(), Outcome::Win);
			assert_eq!(board.js_add(4, Player::Machine).unwrap_err().status, ErrorCode::GameOver);
			assert_eq!(board.js_get_best_move(None), None);
		}

		#[test]
		fn test_constructed_win() {
			let board = ConnectFour::new(create_cells!(35, 36, 37, 38));
			assert_eq!(board.js_status(), Outcome::Win);
		}

		#[test]
		fn test_draw() {
			let mut cells = draw_board();
			cells[0] = Cell::Unset;

			let mut board = ConnectFour::new(cells);
			assert_eq!(board.js_add(0, Player::Human).unwrap(), Outcome::Draw);
		}
	}

	mod get_best_move {
		use super::{super::*, create_board, draw_board};

		// _ _ _ _ _ _ _ (0..7)
		// _ _ _ _ _ _ _ (7..14)
		// _ _ _ _ _ _ _ (14..21)
		// _ _ _ _ _ _ _ (21..28)
		// H H H _ _ _ _ (28..35)
		// M M M v _ _ _ (35..42)
		#[test]
		fn test_takes_horizontal_win() {
			for depth in 1..=7 {
				let mut board = ConnectFour::new(create_board(&[28, 29, 30], &[35, 36, 37]));
				assert_eq!(board.get_best_move(depth), Some(3), "depth {depth}");
			}
		}

		// _ _ _ _ _ _ _ (0..7)
		// _ _ _ _ _ _ _ (7..14)
		// _ _ _ _ _ _ v (14..21)
		// _ _ _ _ _ H M (21..28)
		// _ _ _ _ _ H M (28..35)
		// _ _ _ _ _ H M (35..42)
		#[test]
		fn test_takes_vertical_win() {
			for depth in 1..=7 {
				let mut board = ConnectFour::new(create_board(&[26, 33, 40], &[27, 34, 41]));
				assert_eq!(board.get_best_move(depth), Some(6), "depth {depth}");
			}
		}

		// _ _ _ _ _ _ _ (0..7)
		// _ _ _ _ _ _ _ (7..14)
		// _ _ _ _ _ _ _ (14..21)
		// _ _ _ _ _ _ _ (21..28)
		// M _ M _ _ _ _ (28..35)
		// H H H v _ _ _ (35..42)
		#[test]
		fn test_blocks_horizontal_loss() {
			for depth in 2..=7 {
				let mut board = ConnectFour::new(create_board(&[35, 36, 37], &[28, 30]));
				assert_eq!(board.get_best_move(depth), Some(3), "depth {depth}");
			}
		}

		// _ _ _ _ _ _ _ (0..7)
		// _ _ _ _ _ _ _ (7..14)
		// _ _ _ _ _ _ _ (14..21)
		// _ _ _ _ _ _ _ (21..28)
		// _ _ _ _ _ _ _ (28..35)
		// _ _ _ _ _ _ _ (35..42)
		#[test]
		fn test_opens_in_the_centre() {
			let mut board = ConnectFour::new(create_board(&[], &[]));
			assert_eq!(board.get_best_move(5), Some(3));
		}

		// The only free cell is the top of column 0.
		#[test]
		fn test_last_move() {
			let mut cells = draw_board();
			cells[0] = Cell::Unset;

			let mut board = ConnectFour::new(cells);
			assert_eq!(board.get_best_move(5), Some(0));
		}

		#[test]
		fn test_full_board() {
			let mut board = ConnectFour::new(draw_board());
			assert_eq!(board.get_best_move(5), None);
		}
	}

	mod max_top {
		use super::super::*;

		macro_rules! gen_test {
			($($name:ident: [$cells:expr, $outcome:expr],)*) => ($(
				#[test]
				fn $name() {
					let mut board = ConnectFour::new($cells);
					let max = board.max_top(5);

					assert_eq!(max, Some($outcome));
				}
			)*);
		}

		gen_test! {
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ _ _ _ (14..21)
			// _ _ _ _ _ _ _ (21..28)
			// _ _ _ _ _ _ _ (28..35)
			// H H H v _ _ _ (35..42)
			test_stop_horizontal_winning_move: [create_cells!(35, 36, 37), 3],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// v _ _ _ _ _ _ (14..21)
			// H _ _ _ _ _ _ (21..28)
			// H _ _ _ _ _ _ (28..35)
			// H _ _ _ _ _ _ (35..42)
			test_stop_vertical_winning_move: [create_cells!(21, 28, 35), 0],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ H _ _ _ _ _ (14..21)
			// _ _ H _ _ _ _ (21..28)
			// _ _ _ H _ _ _ (28..35)
			// _ _ _ _ v _ _ (35..42)
			test_stop_tl_br_winning_move: [create_cells!(15, 23, 31), 4],
			// _ _ _ _ _ _ _ (0..7)
			// _ _ _ _ _ _ _ (7..14)
			// _ _ _ _ H _ _ (14..21)
			// _ _ _ H _ _ _ (21..28)
			// _ _ H _ _ _ _ (28..35)
			// _ v _ _ _ _ _ (35..42)
			test_stop_bl_tr_winning_move: [create_cells!(18, 24, 30), 1],
		}
	}
}
