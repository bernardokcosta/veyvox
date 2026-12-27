# Direct links between the players of a game

## Problem

A real-time game in a call lags far more than the same game on its own site,
where the players' browsers are connected to each other. Measured with a real
LiveKit 1.13.11, six Chrome players and a network that delays packets by 25 to
37 ms and loses 2 % of them on each leg:

| Host to player | Delay p50 / p95 / p99 | Lost | Longest gap |
|---|---|---|---|
| One message per player, 30 a second, 750 bytes (what games do today) | 84 / 133 / 169 ms | 28 % | – |
| One message for all, 30 a second, 850 bytes | 63 / 73 / 142 ms | 3 % | about 1.1 s |
| One message for all, 60 a second, 850 bytes | 64 / 149 / 831 ms | – | 1.1 s |
| Direct, 60 a second, 350 bytes | – | 2 % | 59 ms |

A dash was not recorded. Two causes:

- LiveKit's data channel is SCTP on both legs. Its server's SCTP stack waits at
  least one second before it goes on after some losses, `lossy` or not. No client
  can change that.
- The more and the larger the messages, the longer they wait in that channel.

## Decision

The host page (not the iframe) opens one `RTCPeerConnection` to each peer of the
same game room and sends `fast` through it. Where that does not work, `fast` goes
through the call as before. Details are in
[games-platform.md](../../systems/games-platform.md) 4.3.

- **The bridge does not change for a game.** It gains `direct` on a peer and
  `features.realtimeDirect`, so a game can send more often to those it applies to.
- **Older clients** ignore the topic the connections are arranged on, never say
  `ready` and are reached through the call. No address is sent to them.
- **No setting and no server change.** STUN and TURN servers are the ones LiveKit
  gives the call. LiveKit's own TURN refuses to relay between two of its users, so
  two players who both need a relay stay on the call.

### Addresses

The design of 2026-12-24 turned WebRTC between iframes down, partly because it
shows players' addresses to each other. It still does. The owner of the project
accepted that for people who have the same game room open: they are in a call
together and chose to play. It does not extend to others in the call, and a game
cannot read the addresses.

### Alternatives

- *Tuning the messages alone.* Done too, in the game. It brings the losses down
  and leaves the freezes of one second.
- *Reliable data, or a WebSocket.* One lost packet delays all that follow.
- *A tunnel or proxy in front of the server.* Carries no UDP of the call and adds
  a leg.
