use std::cmp;

use napi::{
	bindgen_prelude::{AsyncTask, Uint8Array},
	Env, Error, Task,
};

use crate::{clamp_depth, many_eq, parse_board, parse_index, Cell, ErrorCode, Outcome, Player, Result};

pub const BOARD_WIDTH: usize = 3;
pub const BOARD_HEIGHT: usize = 3;
pub const BOARD_CELLS: usize = BOARD_WIDTH * BOARD_HEIGHT;
/// Searches the whole game: any lower depth can lose.
pub const DEFAULT_DEPTH: i32 = 9;

const OUTCOME_HUMAN_WINS: i8 = -20;
const OUTCOME_MACHINE_WINS: i8 = 20;
const OUTCOME_DRAW: i8 = 0;

pub type AiCells = [Cell; BOARD_CELLS];

#[napi]
#[derive(Clone)]
pub struct TicTacToe {
	cells: AiCells,
	empty: u8,
	outcome: Outcome,
}

impl TicTacToe {
	pub fn new(cells: AiCells) -> Self {
		let empty = cells.iter().filter(|&&c| c == Cell::Unset).count() as u8;

		let mut board = Self { cells, empty, outcome: Outcome::Continue };
		board.outcome = if (0..BOARD_CELLS).any(|i| board.cells[i] != Cell::Unset && board.status(i)) {
			Outcome::Win
		} else if board.empty == 0 {
			Outcome::Draw
		} else {
			Outcome::Continue
		};
		board
	}

	fn status_horizontal(&self, cell: usize) -> bool {
		match cell {
			0..=2 => many_eq!(self.cells[0], self.cells[1], self.cells[2]),
			3..=5 => many_eq!(self.cells[3], self.cells[4], self.cells[5]),
			6..=8 => many_eq!(self.cells[6], self.cells[7], self.cells[8]),
			_ => unsafe { std::hint::unreachable_unchecked() },
		}
	}

	fn status_vertical(&self, cell: usize) -> bool {
		match cell {
			0 | 3 | 6 => many_eq!(self.cells[0], self.cells[3], self.cells[6]),
			1 | 4 | 7 => many_eq!(self.cells[1], self.cells[4], self.cells[7]),
			2 | 5 | 8 => many_eq!(self.cells[2], self.cells[5], self.cells[8]),
			_ => unsafe { std::hint::unreachable_unchecked() },
		}
	}

	fn status_diagonal_tl(&self, cell: usize) -> bool {
		match cell {
			0 | 4 | 8 => many_eq!(self.cells[0], self.cells[4], self.cells[8]),
			_ => false,
		}
	}

	fn status_diagonal_bl(&self, cell: usize) -> bool {
		match cell {
			2 | 4 | 6 => many_eq!(self.cells[2], self.cells[4], self.cells[6]),
			_ => false,
		}
	}

	fn status(&self, cell: usize) -> bool {
		debug_assert!(cell < BOARD_CELLS);

		self.status_horizontal(cell)
			|| self.status_vertical(cell)
			|| self.status_diagonal_bl(cell)
			|| self.status_diagonal_tl(cell)
	}

	fn available(&self, cell: usize) -> bool {
		debug_assert!(cell < BOARD_CELLS);

		self.cells[cell] == Cell::Unset
	}

	fn add(&mut self, cell: usize, player: Cell) {
		debug_assert!(cell < BOARD_CELLS);
		debug_assert!(self.cells[cell] == Cell::Unset);

		self.cells[cell] = player;
		self.empty -= 1;
	}

	fn remove(&mut self, cell: usize) {
		debug_assert!(cell < BOARD_CELLS);
		debug_assert!(self.cells[cell] != Cell::Unset);

		self.cells[cell] = Cell::Unset;
		self.empty += 1;
	}

	fn min(&mut self, last_cell_offset: usize, remaining: u8, alpha: i8, beta: i8) -> i8 {
		if self.status(last_cell_offset) {
			return OUTCOME_MACHINE_WINS;
		}

		if self.empty == 0 || remaining == 0 {
			return OUTCOME_DRAW;
		}

		// Possible values for min_v are:
		// -1 - win
		//  0 - a tie
		//  1 - loss
		//
		// We're initially setting it to 2 as worse than the worst case:
		let mut min_v: i8 = i8::MAX;
		let mut local_beta = beta;

		for cell in 0..BOARD_CELLS {
			if self.cells[cell] == Cell::Unset {
				// On the empty field player Human makes a move and calls Max
				// That's one branch of the game tree:
				self.add(cell, Cell::Human);

				let m = self.max(cell, remaining - 1, alpha, local_beta);

				// Setting back the field to empty:
				self.remove(cell);

				// Fixing the min_v value if needed:
				if m < min_v {
					min_v = m;

					local_beta = cmp::min(local_beta, min_v);
					if alpha >= local_beta {
						break;
					}
				}
			}
		}

		min_v
	}

	/// Maximum is Cell::Machine
	fn max(&mut self, last_cell_offset: usize, remaining: u8, alpha: i8, beta: i8) -> i8 {
		if self.status(last_cell_offset) {
			return OUTCOME_HUMAN_WINS;
		}

		if self.empty == 0 || remaining == 0 {
			return OUTCOME_DRAW;
		}

		// Possible values for max_v are:
		// -1 - loss
		//  0 - a tie
		//  1 - win
		//
		// We're initially setting it to -2 as worse than the worst case:
		let mut max_v: i8 = i8::MIN;
		let mut local_alpha = alpha;

		for cell in 0..BOARD_CELLS {
			if self.cells[cell] == Cell::Unset {
				// On the empty field player Machine makes a move and calls Min
				// That's one branch of the game tree:
				self.add(cell, Cell::Machine);

				let m = self.min(cell, remaining - 1, local_alpha, beta);

				// Setting back the field to empty:
				self.remove(cell);

				// Fixing the max_v value if needed:
				if m > max_v {
					max_v = m;

					local_alpha = cmp::max(local_alpha, max_v);
					if local_alpha >= beta {
						break;
					}
				}
			}
		}

		max_v
	}

	fn max_top(&mut self, remaining: u8) -> Option<usize> {
		if remaining == 0 {
			return None;
		}

		const DEFAULT_ALPHA: i8 = i8::MIN;
		const DEFAULT_BETA: i8 = i8::MAX;

		let mut max_v = i8::MIN;
		let mut column = None;
		for cell in 0..BOARD_CELLS {
			if !self.available(cell) {
				continue;
			}

			// On the empty field player Machine makes a move and calls Min
			// That's one branch of the game tree:
			self.add(cell, Cell::Machine);

			let points = self.min(cell, remaining - 1, DEFAULT_ALPHA, DEFAULT_BETA);

			// Setting back the field to empty:
			self.remove(cell);

			if points > max_v {
				max_v = points;
				column = Some(cell);

				// Break the loop earlier if we have found a winning move:
				if points >= OUTCOME_MACHINE_WINS {
					break;
				}
			}
		}

		column
	}

	/// Returns the optimal move from the AI, `None` if no move was possible.
	pub fn get_best_move(&mut self, maximum_depth: u8) -> Option<usize> {
		// If remaining is 9, then the board is empty.
		//
		// Strategically speaking, the middle position in TicTacToe is always the best,
		// and very often a winner move. The algorithm will always pick this.
		//
		// We have this board:
		// 0 | 1 | 2
		// --+---+--
		// 3 | 4 | 5
		// --+---+--
		// 6 | 7 | 8
		//
		// The center is 4, therefore, we return this number.
		//
		// Hardcoding this is useful, on an empty board, there are 362,880
		// possibilities. On a board with one move in, there are 40,320 possibilities.
		// That's a lot less.
		if self.empty == 9 {
			Some(4)
		} else {
			self.max_top(cmp::min(self.empty, maximum_depth))
		}
	}

	fn best_move(&mut self, depth: Option<i32>) -> Option<u32> {
		if self.outcome != Outcome::Continue {
			return None;
		}

		self.get_best_move(clamp_depth(depth, DEFAULT_DEPTH, BOARD_CELLS)).map(|cell| cell as u32)
	}
}

#[napi]
impl TicTacToe {
	/// Creates a game from a 9-byte board, row by row from the top
	/// (`board[column + row * 3]`): 0 is empty, 1 the human and 2 the machine.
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

	/// Whether `cell` (0-8) is empty.
	///
	/// Throws `ERR_OUT_OF_RANGE`.
	#[napi(js_name = "available")]
	pub fn js_available(&self, cell: i32) -> Result<bool> {
		Ok(self.available(parse_index("cell", cell, BOARD_CELLS)?))
	}

	/// Places `player`'s mark on `cell` (0-8) and returns the new status.
	///
	/// Throws `ERR_OUT_OF_RANGE`, `ERR_GAME_OVER`, or `ERR_OCCUPIED` when the
	/// cell is taken.
	#[napi(js_name = "add")]
	pub fn js_add(&mut self, cell: i32, player: Player) -> Result<Outcome> {
		let cell = parse_index("cell", cell, BOARD_CELLS)?;
		if self.outcome != Outcome::Continue {
			return Err(Error::new(ErrorCode::GameOver, "the game is over"));
		}
		if !self.available(cell) {
			return Err(Error::new(ErrorCode::Occupied, format!("cell {cell} is taken")));
		}

		self.add(cell, player.into());
		self.outcome = if self.status(cell) {
			Outcome::Win
		} else if self.empty == 0 {
			Outcome::Draw
		} else {
			Outcome::Continue
		};
		Ok(self.outcome)
	}

	/// The machine's best cell, searching `depth` plies (default 9, the whole
	/// game, clamped to 1-9), or `null` once the game is over.
	#[napi(js_name = "getBestMove")]
	pub fn js_get_best_move(&self, depth: Option<i32>) -> Option<u32> {
		self.clone().best_move(depth)
	}

	/// `getBestMove` on the libuv thread pool, for searches too slow to run on
	/// the event loop. `add` throws until the promise settles.
	#[napi(js_name = "getBestMoveAsync", ts_return_type = "Promise<number | null>")]
	pub fn js_get_best_move_async(&self, depth: Option<i32>) -> AsyncTask<TicTacToeBestMove> {
		AsyncTask::new(TicTacToeBestMove { board: self.clone(), depth })
	}
}

pub struct TicTacToeBestMove {
	board: TicTacToe,
	depth: Option<i32>,
}

#[napi]
impl Task for TicTacToeBestMove {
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

	macro_rules! create_cells {
		() => ([Cell::Unset; 9]);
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
			let board = TicTacToe::new(cells);

			assert_eq!(board.cells, cells);
			assert_eq!(board.empty, 9);
		}

		#[test]
		fn test_partially_empty() {
			let cells = create_cells!(0, 2, 4);
			let board = TicTacToe::new(cells);

			assert_eq!(board.cells, cells);
			assert_eq!(board.empty, 6);
		}
	}

	mod status_horizontal {
		use super::*;

		macro_rules! test_false {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = TicTacToe::new($cells);
					assert!(!board.status_horizontal($last_cell_offset));
				}
			)*);
		}

		test_false! {
			test_fail_0_0_empty: [create_cells!(0), 0],
			test_fail_0_0_not_full: [create_cells!(0, 1), 0],
			test_fail_0_0_rest_full: [create_cells!(0, 3, 4, 5, 6, 7, 8), 0],
		}

		macro_rules! test_true {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = TicTacToe::new($cells);
					assert!(board.status_horizontal($last_cell_offset));
				}
			)*);
		}

		test_true! {
			test_pass_0_1_full: [create_cells!(0, 1, 2), 0],
			test_pass_1_1_full: [create_cells!(0, 1, 2), 1],
			test_pass_2_1_full: [create_cells!(0, 1, 2), 2],
			test_pass_0_2_full: [create_cells!(3, 4, 5), 3],
			test_pass_1_2_full: [create_cells!(3, 4, 5), 4],
			test_pass_2_2_full: [create_cells!(3, 4, 5), 5],
			test_pass_0_3_full: [create_cells!(6, 7, 8), 6],
			test_pass_1_3_full: [create_cells!(6, 7, 8), 7],
			test_pass_2_3_full: [create_cells!(6, 7, 8), 8],
		}
	}

	mod status_vertical {
		use super::*;

		macro_rules! test_false {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = TicTacToe::new($cells);
					assert!(!board.status_vertical($last_cell_offset));
				}
			)*);
		}

		test_false! {
			test_fail_0_0_empty: [create_cells!(0), 0],
			test_fail_0_0_not_full: [create_cells!(0, 1), 0],
			test_fail_0_0_rest_full: [create_cells!(0, 1, 2, 5, 7, 8), 0],
		}

		macro_rules! test_true {
			($($name:ident: [$cells:expr, $last_cell_offset:expr],)*) => ($(
				#[test]
				fn $name() {
					let board = TicTacToe::new($cells);
					assert!(board.status_vertical($last_cell_offset));
				}
			)*);
		}

		test_true! {
			test_pass_0_1_full: [create_cells!(0, 3, 6), 0],
			test_pass_1_1_full: [create_cells!(0, 3, 6), 3],
			test_pass_2_1_full: [create_cells!(0, 3, 6), 6],
			test_pass_0_2_full: [create_cells!(1, 4, 7), 1],
			test_pass_1_2_full: [create_cells!(1, 4, 7), 4],
			test_pass_2_2_full: [create_cells!(1, 4, 7), 7],
			test_pass_0_3_full: [create_cells!(2, 5, 8), 2],
			test_pass_1_3_full: [create_cells!(2, 5, 8), 5],
			test_pass_2_3_full: [create_cells!(2, 5, 8), 8],
		}
	}

	mod status_diagonal_tl {}

	mod status_diagonal_bl {}

	mod status {}

	mod available {}

	mod js_add {
		use super::{super::*, create_board};

		#[test]
		fn test_empty_cell() {
			let mut board = TicTacToe::new(create_cells!());
			assert_eq!(board.js_add(0, Player::Human).unwrap(), Outcome::Continue);
			assert_eq!(board.cells[0], Cell::Human);
			assert_eq!(board.empty, 8);
		}

		#[test]
		fn test_taken_cell() {
			let mut board = TicTacToe::new(create_cells!(0));
			assert_eq!(board.js_add(0, Player::Human).unwrap_err().status, ErrorCode::Occupied);
		}

		#[test]
		fn test_out_of_range() {
			let mut board = TicTacToe::new(create_cells!());
			assert_eq!(board.js_add(9, Player::Human).unwrap_err().status, ErrorCode::OutOfRange);
			assert_eq!(board.js_add(-1, Player::Human).unwrap_err().status, ErrorCode::OutOfRange);
		}

		#[test]
		fn test_win_ends_the_game() {
			let mut board = TicTacToe::new(create_cells!(0, 1));
			assert_eq!(board.js_add(2, Player::Human).unwrap(), Outcome::Win);
			assert_eq!(board.js_add(3, Player::Machine).unwrap_err().status, ErrorCode::GameOver);
			assert_eq!(board.js_get_best_move(None), None);
		}

		// H | M | H
		// --+---+--
		// H | M | M
		// --+---+--
		// M | H | v
		#[test]
		fn test_draw() {
			let mut board = TicTacToe::new(create_board(&[0, 2, 3, 7], &[1, 4, 5, 6]));
			assert_eq!(board.js_add(8, Player::Human).unwrap(), Outcome::Draw);
		}
	}

	mod remove {}

	mod min {}

	mod max {
		use super::{super::*, create_board};

		// H | M | H
		// --+---+--
		// H | M | M
		// --+---+--
		// M | H | H
		#[test]
		fn test_full_board_is_draw() {
			let mut board = TicTacToe::new(create_board(&[0, 2, 3, 7, 8], &[1, 4, 5, 6]));
			assert_eq!(board.max(8, 3, i8::MIN, i8::MAX), OUTCOME_DRAW);
		}
	}

	mod max_top {}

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

	mod get_best_move {
		use super::{super::*, create_board};

		// H | H | M
		// --+---+--
		// _ | H | M
		// --+---+--
		// _ | _ | v
		#[test]
		fn test_takes_win_outside_first_row() {
			let mut board = TicTacToe::new(create_board(&[0, 1, 4], &[2, 5]));
			assert_eq!(board.get_best_move(9), Some(8));
		}

		/// Plays every human move from this position, answering each with the
		/// machine's best move at the default depth, and asserts the human never
		/// wins.
		fn play_human(board: &mut TicTacToe) {
			for cell in 0..BOARD_CELLS {
				if !board.available(cell) {
					continue;
				}

				board.add(cell, Cell::Human);
				assert!(!board.status(cell), "human won: {:?}", board.cells);
				if board.empty > 0 {
					let reply = board.get_best_move(DEFAULT_DEPTH as u8).expect("no reply");

					board.add(reply, Cell::Machine);
					if !board.status(reply) {
						play_human(board);
					}
					board.remove(reply);
				}
				board.remove(cell);
			}
		}

		#[test]
		fn test_never_loses_human_first() {
			play_human(&mut TicTacToe::new(create_cells!()));
		}

		#[test]
		fn test_never_loses_machine_first() {
			let mut board = TicTacToe::new(create_cells!());
			let first = board.get_best_move(DEFAULT_DEPTH as u8).unwrap();
			board.add(first, Cell::Machine);
			play_human(&mut board);
		}
	}
}
