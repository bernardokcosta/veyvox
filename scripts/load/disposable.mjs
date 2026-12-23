// Opens a brand-new database with the server's own code (schema, migrations,
// pragmas), so the load tools measure what an instance really runs.
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

export const serverDir = path.resolve(import.meta.dirname, '../../packages/server');
const sharedDir = path.resolve(import.meta.dirname, '../../packages/shared');
const load = file => import(pathToFileURL(file).href);

/** `--name <n>` options, all positive integers, plus `--out <dir>`. */
export function readOptions(defaults) {
  const { values } = parseArgs({
    options: Object.fromEntries([...Object.keys(defaults), 'out'].map(name => [name, { type: 'string' }])),
  });
  const options = { out: values.out };
  for (const [name, fallback] of Object.entries(defaults)) {
    const value = values[name] === undefined ? fallback : Number(values[name]);
    if (!Number.isSafeInteger(value) || value < 1) throw new Error(`--${name} must be a positive integer`);
    options[name] = value;
  }
  return options;
}

/**
 * Never touches an existing database: the directory must not exist yet, and is
 * a new temporary one by default. NODE_ENV=test keeps the checkout's `.env`
 * (a real instance's settings) and every outgoing request out of it.
 */
export async function openDisposable(out) {
  let dir;
  if (out) {
    dir = path.resolve(out);
    if (fs.existsSync(dir)) throw new Error(`${dir} already exists. This tool only writes to a new directory.`);
    fs.mkdirSync(dir, { recursive: true });
  } else {
    dir = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-load-'));
  }
  const env = {
    NODE_ENV: 'test',
    DB_PATH: path.join(dir, 'backspace.db'),
    UPLOAD_DIR: path.join(dir, 'uploads'),
    BACKUP_DIR: path.join(dir, 'backups'),
    JWT_SECRET: randomBytes(32).toString('hex'),
  };
  Object.assign(process.env, env);
  delete process.env.BACKUP_OFFSITE_CMD;
  delete process.env.METRICS_PORT;

  const { register } = await load(createRequire(path.join(serverDir, 'package.json')).resolve('tsx/esm/api'));
  register();
  const [database, snowflake, auth, backup, permissions] = await Promise.all([
    load(path.join(serverDir, 'src/db/index.ts')),
    load(path.join(serverDir, 'src/utils/snowflake.ts')),
    load(path.join(serverDir, 'src/utils/auth.ts')),
    load(path.join(serverDir, 'src/utils/backup.ts')),
    load(path.join(sharedDir, 'src/permissions.ts')),
  ]);
  const db = database.getDb();
  return { dir, env, database, db, raw: database.getRawDb(), snowflake, auth, backup, permissions };
}

/** The same numbers on every run and machine, so two reports used the same data. */
function sequence(seed) {
  let state = seed;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 2 ** 32;
  };
}

/** Chat-like text: mostly short lines, a few long ones. */
export function messageText(random) {
  const length = random() < 0.95 ? 10 + Math.floor(random() * 150) : 500 + Math.floor(random() * 1500);
  return 'lorem ipsum dolor sit amet '.repeat(Math.ceil(length / 27)).slice(0, length).trim();
}

/** One space every user belongs to, its text channels, and a message history. */
export function seedDataset(target, { users, channels, messages }) {
  const { db, raw, database: { schema }, snowflake: { generateSnowflake }, permissions } = target;
  const random = sequence(1);
  const createdAt = Date.now();
  const userIds = Array.from({ length: users }, generateSnowflake);
  const spaceId = generateSnowflake();
  const channelIds = Array.from({ length: channels }, generateSnowflake);
  raw.transaction(() => {
    userIds.forEach((id, index) => {
      db.insert(schema.users).values({ id, username: `load_${index}`, passwordHash: 'no-login', createdAt }).run();
    });
    db.insert(schema.spaces).values({ id: spaceId, name: 'Load test', ownerId: userIds[0], createdAt }).run();
    db.insert(schema.roles).values({
      id: spaceId, spaceId, name: '@everyone', createdAt,
      permissions: permissions.permissionsToString(permissions.DEFAULT_EVERYONE_PERMISSIONS),
    }).run();
    for (const userId of userIds) db.insert(schema.spaceMembers).values({ spaceId, userId, joinedAt: createdAt }).run();
    channelIds.forEach((id, position) => {
      db.insert(schema.channels).values({ id, spaceId, name: `load-${position}`, type: 'text', position, createdAt }).run();
    });
    const insert = raw.prepare('INSERT INTO messages (id, channel_id, user_id, content, created_at) VALUES (?, ?, ?, ?, ?)');
    for (let n = 0; n < messages; n++) {
      insert.run(generateSnowflake(), channelIds[n % channels], userIds[Math.floor(random() * users)], messageText(random), createdAt - messages + n);
    }
  })();
  return { userIds, spaceId, channelIds };
}
