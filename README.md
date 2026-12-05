<div align="center">

# @skyra/ai

**Lightning-fast AI for Skyra Project's games**

[![GitHub](https://img.shields.io/github/license/skyra-project/ai)](https://github.com/skyra-project/ai/blob/main/LICENSE.md)
[![npm bundle size](https://img.shields.io/bundlephobia/min/@skyra/ai?logo=webpack&style=flat-square)](https://bundlephobia.com/result?p=@skyra/ai)
[![npm](https://img.shields.io/npm/v/@skyra/ai?color=crimson&logo=npm&style=flat-square)](https://www.npmjs.com/package/@skyra/ai)

</div>

## Description

For a long time we have had games that the users of [Skyra] could play. These games however have always been limited to be played against other users as we had no good way for [Skyra] to be make moves, that would not also make the game way too easy for the users to win. To solve this problem we have made @skyra/ai, an advanced gaming AI for games in [Skyra] making her a serious opponent that will give you a run for your shinies. The AI is written in Rust and loaded through [napi-rs], with prebuilt binaries for every supported platform.

## Installation

```sh
yarn add @skyra/ai
```

## Usage

```typescript
import { ConnectFour } from '@skyra/ai';

const game = new ConnectFour();
game.add(3, 'human'); // 'continue'

const column = game.getBestMove(); // the machine's best column, or null once the game is over
if (column !== null && game.add(column, 'machine') === 'win') {
	// the machine won
}
```

`TicTacToe` has the same shape, with cells 0-8 instead of columns 0-6.

| Member                                              | Description                                                                                                                                                          |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `new ConnectFour(board?)` / `new TicTacToe(board?)` | Starts from an empty board, or from a `Uint8Array` of 42 / 9 cells, row by row from the top (`board[column + row * width]`): 0 is empty, 1 the human, 2 the machine. |
| `board`                                             | The board in the constructor's format, to store and restore a game.                                                                                                  |
| `status`                                            | `'win'`, `'draw'` or `'continue'`.                                                                                                                                   |
| `available(index)`                                  | Whether a column has room / a cell is empty.                                                                                                                         |
| `add(index, player)`                                | Plays for `'human'` or `'machine'` and returns the new `status`.                                                                                                     |
| `getBestMove(depth?)`                               | The machine's best move, searching `depth` plies (default 6 for Connect Four, 9 for Tic-Tac-Toe; clamped to 1 and the board size), or `null` once the game is over.  |
| `getBestMoveAsync(depth?)`                          | `getBestMove` on the libuv thread pool. `add` throws until the promise settles.                                                                                      |

`getBestMove` blocks the calling thread. On a Ryzen 9 3900X, Connect Four takes about 10 ms at depth 7 (up to 30 ms) and 40 ms at depth 8 (up to 240 ms); each extra ply costs roughly 4 times as much. Use `getBestMoveAsync` for anything deeper than 6 in a server.

### Errors

Illegal input throws an `Error` whose `code` is an `ErrorCode`:

| Code                | Thrown when                                                     |
| ------------------- | --------------------------------------------------------------- |
| `ERR_INVALID_BOARD` | The board has the wrong length or a value other than 0, 1 or 2. |
| `ERR_OUT_OF_RANGE`  | The column or cell is outside the board.                        |
| `ERR_OCCUPIED`      | The column is full or the cell is taken.                        |
| `ERR_GAME_OVER`     | `add` is called after a win or a draw.                          |

### Migrating from 2.x

| 2.x                                                      | 3.x                                                  |
| -------------------------------------------------------- | ---------------------------------------------------- |
| `Player.Human`, `Player.Machine`                         | `'human'`, `'machine'`                               |
| `add()` returns `true` on a win                          | `add()` returns `'win'`, `'draw'` or `'continue'`    |
| `finished` (board full)                                  | `status`                                             |
| `getBestMove()` returns `INVALID_INDEX` (255)            | `getBestMove()` returns `null`                       |
| `getBestMove(depth)` searches `depth + 1` plies          | `getBestMove(depth)` searches `depth` plies          |
| Skyra v6 difficulties 3, 5, 7                            | depths 4, 6, 8 for the same moves                    |
| Errors have no code; `TicTacToe.add` rejects empty cells | Errors carry an `ErrorCode`; legal moves never throw |

## Buy us some doughnuts

[Skyra] Project is open source and always will be, even if we don't get donations. That said, we know there are amazing people who
may still want to donate just to show their appreciation. Thanks you very much in advance!

We accept donations through Patreon, BitCoin, Ethereum, and Litecoin. You can use the buttons below to donate through your method of choice.

| Donate With |         QR         |                                                                  Address                                                                  |
| :---------: | :----------------: | :---------------------------------------------------------------------------------------------------------------------------------------: |
|   Patreon   | ![PatreonImage][]  |                                               [Click Here](https://donate.skyra.pw/patreon)                                               |
|   PayPal    |  ![PayPalImage][]  |                                               [Click Here](https://donate.skyra.pw/paypal)                                                |
|   BitCoin   | ![BitcoinImage][]  |         [3JNzCHMTFtxYFWBnVtDM9Tt34zFbKvdwco](bitcoin:3JNzCHMTFtxYFWBnVtDM9Tt34zFbKvdwco?amount=0.01&label=Skyra%20Discord%20Bot)          |
|  Ethereum   | ![EthereumImage][] | [0xcB5EDB76Bc9E389514F905D9680589004C00190c](ethereum:0xcB5EDB76Bc9E389514F905D9680589004C00190c?amount=0.01&label=Skyra%20Discord%20Bot) |
|  Litecoin   | ![LitecoinImage][] |         [MNVT1keYGMfGp7vWmcYjCS8ntU8LNvjnqM](litecoin:MNVT1keYGMfGp7vWmcYjCS8ntU8LNvjnqM?amount=0.01&label=Skyra%20Discord%20Bot)         |

## Contributors

Please make sure to read the [Contributing Guide][contributing] before making a pull request.

Thank you to all the people who already contributed to Skyra Project!

<a href="https://github.com/skyra-project/ai/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=skyra-project/ai" />
</a>

[contributing]: https://github.com/skyra-project/.github/blob/main/.github/CONTRIBUTING.md
[skyra]: https://github.com/skyra-project/ai
[napi-rs]: https://napi.rs
[patreonimage]: https://cdn.skyra.pw/gh-assets/patreon.png
[paypalimage]: https://cdn.skyra.pw/gh-assets/paypal.png
[bitcoinimage]: https://cdn.skyra.pw/gh-assets/bitcoin.png
[ethereumimage]: https://cdn.skyra.pw/gh-assets/ethereum.png
[litecoinimage]: https://cdn.skyra.pw/gh-assets/litecoin.png
