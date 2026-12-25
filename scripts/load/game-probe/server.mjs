// Server half of the probe game: one open room per channel and nothing else.
// The measuring happens between the browsers, over the call's data channel.
export function createGamePlugin(host) {
  const rooms = new Map();
  let nextRoom = 1;
  return {
    createRoom(channelId, userId) {
      const roomId = `probe-${nextRoom++}`;
      rooms.set(roomId, { roomId, channelId, hostId: userId });
      host.notifyChannel(channelId, roomId, true);
      return { roomId, result: {} };
    },
    getState: (roomId) => rooms.get(roomId) ?? null,
    handleCommand: () => ({}),
    listRooms: (channelId) => [...rooms.values()].filter((room) => room.channelId === channelId).map((room) => ({
      roomId: room.roomId,
      gameId: host.gameId,
      version: host.version,
      phase: 'playing',
      playerCount: 1,
      maxPlayers: 6,
      hostId: room.hostId,
      hostName: null,
    })),
    hasActiveRooms: () => rooms.size > 0,
    tick() {},
    dispose() { rooms.clear(); },
  };
}
