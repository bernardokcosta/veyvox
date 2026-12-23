// Creates a disposable instance directory for the k6 script. See README.md.
//
//   node scripts/load/seed.mjs [--out <new dir>] [--users 200] [--channels 5] [--messages 50000]
import fs from 'node:fs';
import path from 'node:path';
import { openDisposable, readOptions, seedDataset, serverDir } from './disposable.mjs';

const options = readOptions({ users: 200, channels: 5, messages: 50_000 });
const target = await openDisposable(options.out);
const { userIds, channelIds } = seedDataset(target, options);
const users = userIds.map((userId, index) => ({
  id: userId, token: target.auth.signJwt({ userId, username: `load_${index}` }),
}));
target.database.closeDatabase();
fs.mkdirSync(target.env.UPLOAD_DIR);

const dataset = { users: options.users, channels: options.channels, messages: options.messages };
const seedFile = path.join(target.dir, 'seed.json');
fs.writeFileSync(seedFile, JSON.stringify({ dataset, users, channelIds }), { mode: 0o600 });

// All virtual users share one address, so the per-address limits have to be off.
const env = {
  ...target.env, HOST: '127.0.0.1', PORT: '3999', DISABLE_RATE_LIMITS: '1', BACKUP_DISABLED: '1',
  METRICS_PORT: '9464', LIVEKIT_URL: '', LIVEKIT_API_KEY: '', LIVEKIT_API_SECRET: '',
};
const envFile = path.join(target.dir, 'server.env');
fs.writeFileSync(envFile, Object.entries(env).map(([key, value]) => `${key}='${value}'\n`).join(''), { mode: 0o600 });

console.log(`Seeded ${dataset.users} users, ${dataset.channels} channels and ${dataset.messages} messages in ${target.dir}

Start the server on it (from ${serverDir}):
  node --env-file="${envFile}" --import tsx/esm src/index.ts

Then run a scenario (from the repository root):
  k6 run -e SEED="${seedFile}" -e SCENARIO=steady scripts/load/ws.k6.js

Delete the directory when you are done.`);
