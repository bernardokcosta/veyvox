# 0011: One API for games, made for real time

- **Status**: Accepted
- **Date**: 2027-01-01

## Problem

Games came into Veyvox as card games: a page in a frame, and JavaScript on the server that answers a command now and
then. Real time was added beside it, piece by piece, and every piece had to be optional so that nothing older broke.
Today a game finds two API versions, features it has to ask for one by one, three ways to send a message and two to
receive one. An action game can be made with that, but whoever makes it writes the hard half again: a clock that agrees
with the server, and fairness for those who are far away.

We measured where a player waits, on a computer with a Radeon RX 6700 XT and a screen with 165 Hz, in milliseconds
(median):

| From | To | Time |
|---|---|---|
| the page of a game | our program for the network, and back | 0.5 |
| a click | the script of the game | 0.3 |
| a click | the picture, in a game that stands still | 17.8 |
| a click | the picture, in a game that always draws | 19 at 165 Hz, 35 at 60 Hz |

So the messages are fast, and the picture is not. Chromium paints for us without a window. There its timers wake up
only every 15.6 ms on Windows, and a picture stands in line for two or three frames.

Nobody but us has made a game for this API yet. Changing it costs nothing now, and a lot later.

## Decision

**There is one API, and it has one version.** A manifest says `"api": 1`. Whatever says something else, or nothing, is
not installed, and a game that was installed before waits for its update. Nothing is optional that every Veyvox has, so
there are no features to ask for. When the API changes in a way that breaks games, the number changes and the old one is
gone.

**A page talks to Veyvox through a module that Veyvox brings.** A game imports `veyvox.js` from its own folder, where the
server puts it. The messages between it and the app are ours alone and can become faster without any game noticing.
It has the clock: `line.time` is the time of the room on the server, steady and never going back, so a page knows which
step of the rules it is showing.

**The rules of a real-time game run on the server**, in `veyvox-play`, and nowhere else. No player is the host, so nobody
has an advantage and nobody can end the game for the others. New for them:

- The manifest says how many steps a second they want, from 10 to 128. Until now it was always 128, also for a game that
  needs 30.
- They hear how long a message takes to each player, and can judge a shot by what the shooter saw.
- A module is compiled once per version and not for every room.

**Direct connections between players are gone.** They were for games in which one player is the host. They told players
each other's address, needed a decision of an admin for each game, and a second network beside the first.

**A game may load the files of its own folder** with `fetch`: models, textures, sounds, WebAssembly. It still reaches
nothing else. A package can have 512 MB unpacked.

**The app shows a game as soon as it is painted.** The program for pages has fine timers, and asks Chromium for a frame
with every frame of the screen instead of letting it stand in line. While a game has the mouse, its movements
come from the sensor and not from the place of the pointer, so Windows does not accelerate them.

With that, on the same computer, from when the app hands the click to the engine until it has the picture:

| | Median | 95 of 100 |
|---|---|---|
| at 60, 165 and 300 Hz | 5.9 | 7.4 |
| at 165 Hz, when the card cannot share pictures | 7.9 | 9.0 |

After that the app draws its window, which waits for the screen once.

## What else was considered

- **Keeping version 1 for the games there are.** There are three, and we make them.
- **Letting the page connect to `veyvox-play` itself.** It would save half a millisecond, and every game would carry
  the connection, its second way for bad networks and its limits.
- **A program of its own for games instead of a page**, on the graphics card without Chromium. It would be a second
  platform with its own sandbox, and a game would not run in a browser any more. Chromium has WebGL and WebGPU, and the
  numbers above say that the time is lost around it, not in it.
- **Sending what happened between two steps** with its exact time. A page knows the time of the room and can write it
  into its own messages, which is as good.
- **Threads with shared memory in a page.** A browser only gives them to a page that nothing of others is in, and
  Veyvox shows videos of others. Workers without shared memory are there.

## What follows

- Juno, Jolf and Juns do not run until they are adapted.
- A server has to be as new as the app for playing, and the other way round. Both say so when they are not.
- Nothing takes away the distance. A player who is 80 ms away learns what the others did 80 ms late. What a game can do is
  show a player's own steps at once and judge shots fairly, and for that it now has what it needs.
