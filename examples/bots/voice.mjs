// A radio in SEVERAL voice channels at once, one seat per channel, so one bot is
// never shared between channels. It plays the Ogg Opus files of a folder, each
// over and over; a file `jazz.opus` is the station `jazz` (see ogg.mjs).
//
//   VEYVOX_URL=https://chat.example.com BOT_TOKEN=... STATIONS=./stations node examples/bots/voice.mjs
//
// /radio <station>  joins the voice channel the person is in and starts that station there
// /leave            leaves the voice channel the person is in (the bot's other seats stay)
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { createBot } from './client.mjs';
import { packetMs, readOpusPackets } from './ogg.mjs';

/** The server plays the packets one after the other, and keeps up to ten seconds of them. */
const SEND_EVERY_MS = 500;
const SEND_AHEAD_MS = 1_500;

const bot = createBot({ baseUrl: process.env.VEYVOX_URL, token: process.env.BOT_TOKEN });

const seats = new Map();    // user id -> voice channel id they sit in, kept from the voice events
const players = new Map();  // voice channel id -> { station, packets, next, sentUntil, muted }, one entry per seat of the bot

/** Null when there is no such station. The name comes from a stranger, so it must not lead out of the folder. */
async function readStation(name) {
  if (!/^[\w-]+$/.test(name)) return null;
  try {
    const packets = readOpusPackets(await readFile(path.join(process.env.STATIONS ?? 'stations', `${name}.opus`)));
    return packets.length > 0 ? packets : null;
  } catch (error) {
    console.warn(`cannot play ${name}: ${error.message}`);
    return null;
  }
}

setInterval(() => {
  const now = Date.now();
  for (const [channelId, player] of players) {
    // After a pause it goes on from now, not from when it was muted.
    player.sentUntil = Math.max(player.sentUntil, now);
    while (!player.muted && player.sentUntil < now + SEND_AHEAD_MS) {
      const packet = player.packets[player.next];
      if (!bot.send({ type: 'bot_voice_sound', channelId, opus: packet.toString('base64') })) break;
      player.next = (player.next + 1) % player.packets.length;
      player.sentUntil += packetMs(packet);
    }
  }
}, SEND_EVERY_MS);

const commands = [
  {
    name: 'radio',
    description: 'Join your voice channel and play a station',
    options: [{ name: 'station', description: 'Which station', type: 'string', required: true }],
  },
  { name: 'leave', description: 'Leave your voice channel' },
];

bot.run(async (event) => {
  if (event.type === 'ready') {
    // After a reconnect the server has already taken the bot out of every voice
    // channel, so nothing here is playing any more.
    players.clear();
    seats.clear();
    for (const [channelId, userIds] of Object.entries(event.voiceStates ?? {})) {
      for (const userId of userIds) seats.set(userId, channelId);
    }
    await bot.api('PUT', '/bots/@me/commands', { commands });
    return;
  }

  if (event.type === 'voice_state_update') {
    if (event.action === 'join') seats.set(event.userId, event.channelId);
    else if (seats.get(event.userId) === event.channelId) seats.delete(event.userId);
    return;
  }

  // A moderator muted one of the bot's seats: that channel's only (`botSeat: true`).
  // Nobody hears it there, so it stops sending; the other seats keep playing.
  if (event.type === 'voice_space_muted' && event.userId === bot.me?.id && event.botSeat) {
    const player = players.get(event.channelId);
    if (player) player.muted = event.muted;
    return;
  }

  // A moderator took the bot out of one channel: drop that player only.
  if (event.type === 'voice_disconnected' && event.userId === bot.me?.id) {
    players.delete(event.channelId);
    return;
  }

  if (event.type !== 'interaction_created') return;
  const { id, command, options, user } = event.interaction;
  const answer = (content) => bot.api('POST', `/interactions/${id}/respond`, { content });
  const channelId = seats.get(user.id);

  if (!channelId) {
    await answer(`<@${user.id}> join a voice channel first`);
    return;
  }

  if (command === 'radio') {
    const packets = await readStation(options.station);
    if (!packets) {
      await answer(`<@${user.id}> there is no station with that name`);
      return;
    }
    bot.send({ type: 'bot_voice_join', channelId });             // a seat of its own, the others stay
    players.set(channelId, { station: options.station, packets, next: 0, sentUntil: 0, muted: players.get(channelId)?.muted ?? false });
    await answer(`<@${user.id}> now playing ${options.station} in your channel (${players.size} voice channel(s) in use)`);
  } else if (command === 'leave') {
    bot.send({ type: 'bot_voice_leave', channelId });
    players.delete(channelId);
    await answer(`<@${user.id}> left your channel`);
  }
});
