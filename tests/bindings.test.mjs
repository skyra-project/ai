import { ConnectFour, TicTacToe } from '../index.mjs';

/**
 * Builds a board from rows, top first: `.` is empty, `H` the human and `M` the machine.
 * @param {string[]} rows
 */
function board(...rows) {
	return Uint8Array.from(rows.join('').replaceAll(' ', ''), (c) => '.HM'.indexOf(c));
}

describe('ConnectFour', () => {
	test('starts empty and in play', () => {
		const game = new ConnectFour();
		expect(game.board).toEqual(new Uint8Array(42));
		expect(game.status).toBe('continue');
		expect(game.getBestMove()).toBe(3);
	});

	test('drops pieces to the bottom and round-trips the board', () => {
		const game = new ConnectFour();
		expect(game.add(3, 'human')).toBe('continue');
		expect(game.add(3, 'machine')).toBe('continue');
		expect(game.board[38]).toBe(1);
		expect(game.board[31]).toBe(2);
		expect(new ConnectFour(game.board).board).toEqual(game.board);
	});

	test('takes a win', () => {
		const game = new ConnectFour(
			board(
				'. . . . . . .',
				'. . . . . . .',
				'. . . . . . .',
				'. . . . . . .',
				'H H H . . . .',
				'M M M . . . .'
			)
		);
		for (let depth = 1; depth <= 7; depth++) expect(game.getBestMove(depth)).toBe(3);
		expect(game.add(3, 'machine')).toBe('win');
		expect(game.status).toBe('win');
		expect(game.getBestMove()).toBeNull();
	});

	test('blocks a loss', () => {
		const game = new ConnectFour(
			board(
				'. . . . . . .',
				'. . . . . . .',
				'. . . . . . .',
				'. . . . . . .',
				'M . M . . . .',
				'H H H . . . .'
			)
		);
		for (let depth = 2; depth <= 7; depth++) expect(game.getBestMove(depth)).toBe(3);
	});

	test('plays a known position', () => {
		const game = new ConnectFour(
			board(
				'. . . . . . .',
				'. . . . . . .',
				'. . . . . . .',
				'. . . M . . .',
				'. . H H . . .',
				'. M H H M . .'
			)
		);
		expect(game.getBestMove(7)).toBe(2);
	});

	test('searches off the event loop', async () => {
		const game = new ConnectFour(board('. . . . . . .'.repeat(5), 'H . . . . . .'));
		const pending = game.getBestMoveAsync(8);
		expect(game.status).toBe('continue');
		expect(() => game.add(6, 'human')).toThrow();
		await expect(pending).resolves.toBe(game.getBestMove(8));
		expect(game.add(6, 'human')).toBe('continue');

		const won = new ConnectFour(board('. . . . . . .'.repeat(5), 'H H H H . . .'));
		await expect(won.getBestMoveAsync()).resolves.toBeNull();
	});

	test('clamps the depth', () => {
		const game = new ConnectFour(board('. . . . . . .'.repeat(5), 'H . . . . . .'));
		expect(game.getBestMove(-5)).toBe(game.getBestMove(1));
		expect(game.getBestMove(0)).toBe(game.getBestMove(1));
	});

	test('throws coded errors on illegal input', () => {
		expect(() => new ConnectFour(new Uint8Array(41))).toThrow(expect.objectContaining({ code: 'ERR_INVALID_BOARD' }));
		expect(() => new ConnectFour(new Uint8Array(42).fill(3))).toThrow(expect.objectContaining({ code: 'ERR_INVALID_BOARD' }));

		const game = new ConnectFour(board('H . . . . . .', 'M . . . . . .', 'H . . . . . .', 'M . . . . . .', 'H . . . . . .', 'M . . . . . .'));
		expect(() => game.add(7, 'human')).toThrow(expect.objectContaining({ code: 'ERR_OUT_OF_RANGE' }));
		expect(() => game.available(-1)).toThrow(expect.objectContaining({ code: 'ERR_OUT_OF_RANGE' }));
		expect(game.available(0)).toBe(false);
		expect(() => game.add(0, 'human')).toThrow(expect.objectContaining({ code: 'ERR_OCCUPIED' }));

		const won = new ConnectFour(board('. . . . . . .'.repeat(5), 'H H H H . . .'));
		expect(won.status).toBe('win');
		expect(() => won.add(5, 'machine')).toThrow(expect.objectContaining({ code: 'ERR_GAME_OVER' }));
	});
});

describe('TicTacToe', () => {
	test('opens in the centre', () => {
		expect(new TicTacToe().getBestMove()).toBe(4);
	});

	test('defends a corner opening at the default depth', async () => {
		const game = new TicTacToe(board('H . .', '. . .', '. . .'));
		expect(game.getBestMove()).toBe(4);
		await expect(game.getBestMoveAsync()).resolves.toBe(4);
	});

	test('takes a win', () => {
		const game = new TicTacToe(board('H H M', '. H M', '. . .'));
		expect(game.getBestMove(9)).toBe(8);
		expect(game.add(8, 'machine')).toBe('win');
		expect(game.getBestMove()).toBeNull();
	});

	test('blocks a loss', () => {
		const game = new TicTacToe(board('H . .', '. M .', '. . .'));
		expect(game.add(1, 'human')).toBe('continue');
		for (let depth = 2; depth <= 9; depth++) expect(game.getBestMove(depth)).toBe(2);
	});

	test('reports a draw', () => {
		const game = new TicTacToe(board('H M H', 'H M M', 'M H .'));
		expect(game.add(8, 'human')).toBe('draw');
		expect(game.status).toBe('draw');
		expect(game.getBestMove()).toBeNull();
	});

	test('throws coded errors on illegal input', () => {
		expect(() => new TicTacToe(new Uint8Array(8))).toThrow(expect.objectContaining({ code: 'ERR_INVALID_BOARD' }));

		const game = new TicTacToe();
		expect(game.add(0, 'human')).toBe('continue');
		expect(() => game.add(0, 'machine')).toThrow(expect.objectContaining({ code: 'ERR_OCCUPIED' }));
		expect(() => game.add(9, 'machine')).toThrow(expect.objectContaining({ code: 'ERR_OUT_OF_RANGE' }));
	});
});
