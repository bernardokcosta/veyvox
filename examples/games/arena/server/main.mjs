/** The rooms of the arena. What happens in a match is in `rules/`, which `veyvox-play` calculates. */

const MAX_PLAYERS = 16;

export function createGamePlugin(host) {
  const rooms = new Map();

  const leave = (room, userId) => {
    if (!room.players.delete(userId)) return;
    if (room.players.size === 0) rooms.delete(room.id);
    host.notifyChannel(room.channelId, room.id, true);
  };

  return {
    createRoom(channelId, userId) {
      const room = { id: crypto.randomUUID(), channelId, hostId: userId, players: new Set([userId]) };
      rooms.set(room.id, room);
      return { roomId: room.id, result: {}, simulation: {} };
    },

    getState(roomId) {
      return { players: [...rooms.get(roomId).players] };
    },

    handleCommand(roomId, channelId, userId, body) {
      const room = rooms.get(roomId);
      if (body?.type === 'leave') {
        leave(room, userId);
      } else if (body?.type === 'join' && (room.players.has(userId) || room.players.size < MAX_PLAYERS)) {
        room.players.add(userId);
        host.notifyChannel(channelId, roomId, true);
      } else {
        throw new Error('validation_failed');
      }
      return {};
    },

    listRooms(channelId) {
      const open = [...rooms.values()].filter((room) => room.channelId === channelId);
      return open.map((room) => ({
        roomId: room.id,
        gameId: host.gameId,
        version: host.version,
        phase: 'playing',
        playerCount: room.players.size,
        maxPlayers: MAX_PLAYERS,
        hostId: room.hostId,
        hostName: null,
      }));
    },

    /** Whoever left the call is not in the room any more. */
    tick() {
      for (const room of rooms.values()) {
        for (const userId of room.players) {
          if (!host.isUserInVoice(room.channelId, userId)) leave(room, userId);
        }
      }
    },

    dispose() {
      rooms.clear();
    },
  };
}
