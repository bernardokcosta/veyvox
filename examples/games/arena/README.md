# Arena

A shooter in 3D for up to 16 people, as an example of a game in real time. It uses all that
Veyvox has for such games: the match is calculated by the server, every page calculates its own
player ahead, and whoever aims at what they see hits it, however far away they are.

| Folder | What it is |
|---|---|
| `rules/` | The rules, in Rust without any dependency. One module runs in `veyvox-play` and in the page |
| `web/` | The page: mouse, keys and WebGL 2. It has no rules of its own |
| `server/` | The rooms |
| `stand-in.js`, `try.mjs` | To try it in a browser without Veyvox, with a network as bad as you like |

## To try it

Needs Rust with `rustup target add wasm32-unknown-unknown`, and Node.

```bash
node examples/games/arena/build.mjs http://localhost:8099   # where the package will be
node examples/games/arena/try.mjs                           # the address says how the network is
```

For a real server, put the two files of `dist/` at the address that you gave `build.mjs`, and install
`manifest.json` in the settings of the instance, under Games. A server lets you do that from your own computer with
`GAMES_FROM_THIS_MACHINE=true`.

## How it works

- **A step is a step everywhere.** `Body::step` takes how somebody is, and what they press and where
  they look, and gives how they are 1/64 of a second later. The server and the page call the same code. The
  result is rounded after each step, so both have the same bits.
- **The page is ahead.** It calculates the step that the server will calculate when the input
  arrives: half the way of a message, and a little for what varies. So a key is seen with the next picture.
- **The server has the last word.** Every picture says how the player was after a step. If the page had
  something else for that step, it takes what the server says and calculates again what came after
  it. What is left of the difference goes away within a few pictures.
- **Inputs come twelve times.** Each message has the last twelve steps, so a lost one is not noticed.
- **Others are shown a little late**, between two pictures that are there already. So they never jump.
- **The server looks back.** A shot says how far behind the shooter sees the others. The server puts them
  where they were then, and not further back than the connection of the shooter explains.

`rules/tests/network.rs` plays whole matches over networks with up to 150 ms and 5 % loss, and
checks that nobody is put back, that others do not jump, and that whoever aims well hits.

## What you may do with it

It belongs to Veyvox and has its license, AGPL-3.0-only.
