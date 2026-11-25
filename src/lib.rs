#![deny(clippy::all)]

#[macro_use]
extern crate napi_derive;

use napi::Error;

mod games {
	pub mod connect_four;
	pub mod tic_tac_toe;
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
	Unset,
	Human,
	Machine,
}

impl TryFrom<u8> for Cell {
	type Error = ();

	fn try_from(value: u8) -> std::result::Result<Self, Self::Error> {
		match value {
			0 => Ok(Cell::Unset),
			1 => Ok(Cell::Human),
			2 => Ok(Cell::Machine),
			_ => Err(()),
		}
	}
}

/// A player who can make a move. On a board, `human` is stored as 1 and
/// `machine` as 2.
#[napi(string_enum = "lowercase")]
#[derive(Debug, PartialEq)]
pub enum Player {
	Human,
	Machine,
}

impl From<Player> for Cell {
	fn from(value: Player) -> Self {
		match value {
			Player::Human => Cell::Human,
			Player::Machine => Cell::Machine,
		}
	}
}

/// The state of a game: someone has won, the board is full, or play goes on.
#[napi(string_enum = "lowercase")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
	Win,
	Draw,
	Continue,
}

/// The `code` of every error thrown by the games.
#[napi(string_enum)]
#[derive(Debug, PartialEq)]
pub enum ErrorCode {
	/// The board has the wrong length or holds a value other than 0, 1 or 2.
	#[napi(value = "ERR_INVALID_BOARD")]
	InvalidBoard,
	/// The column or cell is outside the board.
	#[napi(value = "ERR_OUT_OF_RANGE")]
	OutOfRange,
	/// The column is full or the cell is taken.
	#[napi(value = "ERR_OCCUPIED")]
	Occupied,
	/// The game already has a winner or a full board.
	#[napi(value = "ERR_GAME_OVER")]
	GameOver,
}

impl AsRef<str> for ErrorCode {
	fn as_ref(&self) -> &str {
		match self {
			ErrorCode::InvalidBoard => "ERR_INVALID_BOARD",
			ErrorCode::OutOfRange => "ERR_OUT_OF_RANGE",
			ErrorCode::Occupied => "ERR_OCCUPIED",
			ErrorCode::GameOver => "ERR_GAME_OVER",
		}
	}
}

pub type Result<T> = napi::Result<T, ErrorCode>;

pub const DEFAULT_DEPTH: i32 = 5;

pub fn parse_board<const N: usize>(board: &[u8]) -> Result<[Cell; N]> {
	if board.len() != N {
		return Err(Error::new(ErrorCode::InvalidBoard, format!("board must have exactly {N} cells")));
	}

	let mut cells = [Cell::Unset; N];
	for (cell, &value) in cells.iter_mut().zip(board) {
		*cell = Cell::try_from(value)
			.map_err(|_| Error::new(ErrorCode::InvalidBoard, format!("{value} is not a cell, use 0, 1 or 2")))?;
	}

	Ok(cells)
}

pub fn parse_index(name: &str, value: i32, length: usize) -> Result<usize> {
	usize::try_from(value)
		.ok()
		.filter(|&index| index < length)
		.ok_or_else(|| Error::new(ErrorCode::OutOfRange, format!("{name} {value} is outside 0..{}", length - 1)))
}

/// Clamps a search depth to `1..=cells`.
pub fn clamp_depth(depth: Option<i32>, cells: usize) -> u8 {
	depth.unwrap_or(DEFAULT_DEPTH).clamp(1, cells as i32) as u8
}

#[macro_export]
macro_rules! many_eq {
	($x:expr, $y:expr $(,$rest:expr)* $(,)?) => {
		$x == $y && many_eq!($y $(,$rest)*)
	};
	($x:expr) => { true };
}
