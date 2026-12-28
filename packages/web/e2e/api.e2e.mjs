// Every method of the API client against a real server. The answers are held
// against the types the client declares for them, so that a field that is
// renamed or left out on one side shows here. Games and calls have their own.
import fs from 'node:fs';
import path from 'node:path';
import { overrideSetVersion, overrideVersion, rolePermissionsVersion } from '@veyvox/shared/src/permissions';
import ts from 'typescript';
import { afterAll, beforeAll, expect, it } from 'vitest';
import { createApiClient } from '../src/api/client';
import { png, wav } from './samples.mjs';
import { openStand } from './stand.mjs';

const WEB = path.resolve(import.meta.dirname, '..');
const SEND_MESSAGES = '1024';
const SEND_AND_HISTORY = '3072';
const PASSWORD = 'a password for alice';
const NEXT_PASSWORD = 'another password for alice';
const HOUR_MS = 3_600_000;

let stand;
let anyone;
let alice;
let bob;
let carol;
let space;
let role;
let text;
let voice;
let category;
let inviteCode;
let firstMessage;

/** What was answered, by the name of the method in the client. */
const answers = [];

/** Runs one method and keeps its answer. */
async function call(client, method, ...values) {
  const [name, group] = method.split('.').reverse();
  const owner = method.split('.').slice(0, -1).reduce((part, key) => part[key], client);
  if (typeof owner?.[name] !== 'function') throw new Error(`The client has no ${group}.${name}`);

  let answer;
  try {
    answer = await owner[name](...values);
  } catch (error) {
    throw new Error(`${method}: ${error.status ?? ''} ${error.code ?? ''} ${error.message}`, { cause: error });
  }
  if (answer !== undefined) answers.push([method, answer]);
  return answer;
}

/** The code with which the server refuses. */
async function refusal(run) {
  try {
    await run();
  } catch (error) {
    return error.code;
  }
  throw new Error('It was not refused');
}

async function signUp(username, password = PASSWORD) {
  const session = await call(anyone, 'auth.register', { username, password, displayName: username, avatarColor: 'mint' });
  const person = { id: session.user.id, token: session.token };
  person.api = createApiClient(stand.origin, () => person.token);
  return person;
}

/** As the resumable upload of the client does it, in one part. */
async function upload(person, name, type, body) {
  const encode = (value) => Buffer.from(value).toString('base64');
  const headers = { authorization: `Bearer ${person.token}`, 'tus-resumable': '1.0.0' };
  const created = await fetch(`${stand.origin}/api/files`, {
    method: 'POST',
    headers: { ...headers, 'upload-length': String(body.length), 'upload-metadata': `filename ${encode(name)},filetype ${encode(type)}` },
  });
  const finished = await fetch(new URL(created.headers.get('location'), stand.origin), {
    method: 'PATCH',
    headers: { ...headers, 'upload-offset': '0', 'content-type': 'application/offset+octet-stream' },
    body,
  });
  expect(finished.ok).toBe(true);
  return finished.json();
}

/** Compiles the answers as values of the declared types and returns the complaints. */
function mismatches() {
  const lines = ["import type { VeyvoxApiClient } from '../src/api/client';", 'type Answer<F> = F extends (...values: never[]) => Promise<infer T> ? T : never;'];
  const methods = answers.map(([method, answer], index) => {
    const type = method.split('.').map((key) => `['${key}']`).join('');
    lines.push(`export const answer${index}: Answer<VeyvoxApiClient${type}> = ${JSON.stringify(answer)};`);
    return method;
  });
  const file = path.join(import.meta.dirname, '.answers.ts');
  fs.writeFileSync(file, lines.join('\n'));

  try {
    const { config } = ts.readConfigFile(path.join(WEB, 'tsconfig.json'), ts.sys.readFile);
    const { options } = ts.convertCompilerOptionsFromJson(config.compilerOptions, WEB);
    const program = ts.createProgram([file, path.join(WEB, 'src/vite-env.d.ts')], options);
    const source = program.getSourceFile(file);
    return program.getSemanticDiagnostics(source).map(({ start, messageText }) => {
      const { line } = source.getLineAndCharacterOfPosition(start);
      return `${methods[line - 2]}: ${ts.flattenDiagnosticMessageText(messageText, ' ')}`;
    });
  } finally {
    fs.rmSync(file);
  }
}

beforeAll(async () => {
  stand = await openStand();
  anyone = createApiClient(stand.origin, () => null);
});
afterAll(() => stand?.close());

it('signs up and changes an account', async () => {
  await call(anyone, 'auth.checkUsername', 'alice');
  await call(anyone, 'instance.info');
  alice = await signUp('alice');
  bob = await signUp('bob');
  carol = await signUp('carol');
  await call(anyone, 'auth.login', { username: 'alice', password: PASSWORD });

  await call(alice.api, 'users.me');
  const changed = await call(alice.api, 'users.update', { displayName: 'Alice', bio: 'About', customStatus: 'Busy', status: 'dnd', accentColor: '#112233', avatarColor: 'rose', discoverable: true, showActivity: true, developerMode: true });
  expect(changed).toMatchObject({ displayName: 'Alice', bio: 'About', customStatus: 'Busy', accentColor: '#112233', avatarColor: 'rose', developerMode: true });
  await call(alice.api, 'users.get', bob.id);
  await call(alice.api, 'users.verifyPassword', PASSWORD);
  const { token } = await call(alice.api, 'users.changePassword', { currentPassword: PASSWORD, newPassword: NEXT_PASSWORD });
  alice.token = token;
});

it('makes a space with channels, categories and roles', async () => {
  space = await call(alice.api, 'spaces.create', { name: 'Club' });
  await call(alice.api, 'spaces.list');
  const changed = await call(alice.api, 'spaces.update', space.id, { description: 'About', visibility: 'request', avatarColor: 'mint', ownerTitle: 'Boss', ownerDisplay: { crown: true, color: '#ff0000' } });
  expect(changed).toMatchObject({ description: 'About', visibility: 'request', ownerTitle: 'Boss' });

  text = await call(alice.api, 'channels.create', space.id, { name: 'chat', type: 'text', topic: 'Topic' });
  voice = await call(alice.api, 'channels.create', space.id, { name: 'talk', type: 'voice' });
  expect(await call(alice.api, 'channels.update', voice.id, { voiceBitrateKbps: 64 })).toMatchObject({ voiceBitrateKbps: 64 });
  expect(await call(alice.api, 'spaces.update', space.id, { afkChannelId: voice.id, afkTimeoutSeconds: 900 })).toMatchObject({ afkChannelId: voice.id, afkTimeoutSeconds: 900 });
  await call(alice.api, 'spaces.update', space.id, { afkChannelId: null });
  await call(alice.api, 'channels.list', space.id);

  category = await call(alice.api, 'categories.create', space.id, 'Things');
  await call(alice.api, 'categories.update', category.id, { name: 'Other things', position: 0 });
  expect(await call(alice.api, 'channels.update', text.id, { name: 'talk-here', topic: 'New', categoryId: category.id, position: 1 })).toMatchObject({ name: 'talk-here', topic: 'New', categoryId: category.id });
  await call(alice.api, 'channels.updateLayout', space.id, {
    channels: [{ id: text.id, position: 0, categoryId: category.id }, { id: voice.id, position: 1, categoryId: null }],
    categories: [{ id: category.id, position: 0 }],
  });

  role = await call(alice.api, 'roles.create', space.id, { name: 'Helpers', color: '#00ff00', permissions: SEND_MESSAGES, mentionable: true, hoisted: true });
  // Both sides calculate the version of what an edit started from.
  const change = { name: 'Friends', permissions: SEND_AND_HISTORY, permissionsVersion: rolePermissionsVersion(role.permissions) };
  expect(await call(alice.api, 'roles.update', space.id, role.id, change)).toMatchObject({ name: 'Friends', permissions: SEND_AND_HISTORY });
  expect(await refusal(() => alice.api.roles.update(space.id, role.id, change))).toBe('role_permissions_conflict');
});

it('changes who may do what in a channel and category', async () => {
  const change = { targetType: 'role', targetId: role.id, allow: SEND_MESSAGES, deny: '0' };
  await call(alice.api, 'channels.putOverride', text.id, change);
  const [ofChannel] = await call(alice.api, 'channels.getOverrides', text.id);
  expect(await refusal(() => alice.api.channels.putOverride(text.id, { ...change, version: 'an old one' }))).toBe('overrides_conflict');
  await call(alice.api, 'channels.deleteOverride', text.id, 'role', role.id, overrideVersion(ofChannel));

  await call(alice.api, 'categories.putOverride', category.id, change);
  const [ofCategory] = await call(alice.api, 'categories.getOverrides', category.id);
  await call(alice.api, 'categories.deleteOverride', category.id, 'role', role.id, ofCategory.version);
  await call(alice.api, 'channels.viewers', text.id);

  await alice.api.channels.putOverride(text.id, change);
  await call(alice.api, 'channels.syncOverrides', text.id, overrideSetVersion(await alice.api.channels.getOverrides(text.id)));
  expect(await alice.api.channels.getOverrides(text.id)).toEqual([]);
});

it('lets people into a space', async () => {
  ({ inviteCode } = await call(alice.api, 'spaces.invite', space.id));
  await call(anyone, 'spaces.invitePreview', inviteCode);
  expect(await refusal(() => bob.api.spaces.joinByCode(inviteCode))).toBe('join_request_required');

  const request = await call(bob.api, 'joinRequests.request', space.id, 'Please');
  await call(bob.api, 'joinRequests.mine', 'pending');
  await call(alice.api, 'joinRequests.list', space.id, 'pending');
  await call(alice.api, 'joinRequests.decide', space.id, request.id, 'accept');

  await alice.api.spaces.update(space.id, { visibility: 'private' });
  await call(carol.api, 'spaces.joinByCode', inviteCode);
  expect(await refusal(() => carol.api.spaces.join(space.id, { inviteCode }))).toBe('already_member');

  await call(alice.api, 'spaces.members', space.id);
  expect(await call(alice.api, 'spaces.updateMember', space.id, bob.id, { roleIds: [role.id], nickname: 'Bobby' })).toMatchObject({ nickname: 'Bobby', roles: [{ id: role.id }] });
  await call(alice.api, 'spaces.get', space.id);
  await call(alice.api, 'users.getMutuals', bob.id);
});

it('writes, finds and marks messages', async () => {
  const picture = await upload(alice, 'picture.png', 'image/png', png());
  firstMessage = await call(alice.api, 'channels.sendMessage', text.id, { content: `Hello <@${bob.id}>`, attachments: [picture.id], clientId: 'first-message' });
  const reply = await call(bob.api, 'channels.sendMessage', text.id, { content: 'An answer', replyToId: firstMessage.id });
  await call(bob.api, 'channels.sendMessageReceipt', text.id, { content: 'More' });
  await call(alice.api, 'channels.messages', text.id);
  expect(await call(alice.api, 'channels.messages', text.id, reply.id, 10)).toHaveLength(1);
  expect(await call(alice.api, 'channels.messagesAfter', text.id, firstMessage.id, 10)).toHaveLength(2);
  await call(alice.api, 'channels.messagesAround', text.id, firstMessage.id, 10);
  await call(alice.api, 'messages.update', firstMessage.id, { content: 'Hello again' });

  await call(alice.api, 'channels.pinMessage', text.id, firstMessage.id);
  await call(alice.api, 'channels.pins', text.id);
  await call(alice.api, 'channels.ackPins', text.id, Date.now());
  await call(alice.api, 'channels.unpinMessage', text.id, firstMessage.id);

  const everything = { q: 'answer', from: 'bob', before: '2100-01-01', after: '2000-01-01', offset: 0, limit: 10 };
  expect((await call(alice.api, 'search.channel', text.id, everything)).results).toHaveLength(1);
  expect((await call(alice.api, 'search.channel', text.id, { has: 'image' })).results).toHaveLength(1);

  await call(alice.api, 'bookmarks.add', 'channel', reply.id);
  expect(await call(alice.api, 'bookmarks.keys', 'channel', text.id)).toHaveLength(1);
  await call(alice.api, 'bookmarks.list', { limit: 5 });
  await call(alice.api, 'bookmarks.remove', 'channel', reply.id);
  await call(alice.api, 'messages.delete', reply.id);

  await call(alice.api, 'notificationSettings.updateSpace', space.id, { level: 'all', mute: '1h', suppressEveryone: true, suppressRoles: true });
  await call(alice.api, 'notificationSettings.updateChannel', text.id, { level: 'nothing', mute: 'indefinite' });
  await call(alice.api, 'notificationSettings.list');
});

it('makes friends and talks to them', async () => {
  await call(alice.api, 'social.search', 'bob');
  await call(bob.api, 'social.discover', 'ali', 10, 0);
  const toBob = await call(alice.api, 'social.sendRequest', { username: 'bob' });
  await call(bob.api, 'social.requests');
  await call(bob.api, 'social.updateRequest', toBob.requestId, 'accepted');
  const toCarol = await call(alice.api, 'social.sendRequest', { username: 'carol' });
  await call(alice.api, 'social.cancelRequest', toCarol.requestId);
  const again = await alice.api.social.sendRequest({ username: 'carol' });
  await carol.api.social.updateRequest(again.requestId, 'accepted');
  expect(await call(alice.api, 'social.friends')).toHaveLength(2);

  const dm = await call(alice.api, 'dm.create', { userId: bob.id });
  const note = await upload(bob, 'note.txt', 'text/plain', Buffer.from('A note'));
  const hello = await call(alice.api, 'dm.sendMessage', dm.id, { content: 'Hello bob' });
  await call(bob.api, 'dm.sendMessage', dm.id, { content: 'Hello alice', replyToId: hello.id, attachments: [note.id] });
  await call(bob.api, 'dm.sendMessageReceipt', dm.id, { content: 'More' });
  await call(alice.api, 'dm.list');
  await call(alice.api, 'dm.messages', dm.id);
  expect(await call(alice.api, 'dm.messagesAfter', dm.id, hello.id)).toHaveLength(2);
  await call(alice.api, 'dm.messagesAround', dm.id, hello.id);
  await call(alice.api, 'dm.updateMessage', hello.id, { content: 'Hello again' });
  await call(alice.api, 'dm.pinMessage', dm.id, hello.id);
  await call(alice.api, 'dm.pins', dm.id);
  await call(bob.api, 'dm.ackPins', dm.id, Date.now());
  await call(alice.api, 'dm.unpinMessage', dm.id, hello.id);
  expect((await call(alice.api, 'search.dm', dm.id, { q: 'alice', limit: 5 })).results).toHaveLength(1);
  await call(alice.api, 'dm.deleteMessage', hello.id);
  await call(alice.api, 'dm.spaceInvite', { target: { userId: bob.id }, spaceId: space.id, spaceInstanceOrigin: '', inviteCode });

  const group = await call(alice.api, 'dm.createGroup', { users: [{ id: bob.id }, { id: carol.id }] });
  await call(alice.api, 'dm.updateMetadata', group.id, { name: 'Group' });
  await call(alice.api, 'dm.kickMember', group.id, carol.id);
  await call(alice.api, 'dm.addMember', group.id, { userId: carol.id });
  await call(alice.api, 'dm.transferOwnership', group.id, { newOwnerId: bob.id });
  await call(alice.api, 'dm.leave', group.id);

  await call(alice.api, 'users.setSidebarDms', [dm.id]);
  await call(alice.api, 'dm.close', dm.id);
  await call(alice.api, 'social.removeFriend', carol.id);
  const arranged = await call(alice.api, 'spaceLayout.update', {
    items: [{ t: 'f', id: 'new:1' }],
    folders: { 'new:1': { name: 'Folder', color: '#abcdef', spaceIds: [space.id] } },
    updatedAt: Date.now(),
  });
  expect(arranged.folders).toMatchObject([{ name: 'Folder', spaceIds: [space.id] }]);
});

it('keeps sounds, stickers and pictures', async () => {
  const picture = (shade) => png(shade).toString('base64');
  const { settings } = await call(alice.api, 'soundboard.list', space.id);
  expect(await call(alice.api, 'soundboard.settings', space.id, { ...settings, maxSounds: 50 })).toMatchObject({ maxSounds: 50 });
  const sound = await call(alice.api, 'soundboard.upload', space.id, { name: 'Beep', emoji: '🔔', audio: wav().toString('base64') });
  await call(alice.api, 'soundboard.update', space.id, sound.id, { name: 'Boop', emoji: '🔔' });
  await call(alice.api, 'soundboard.remove', space.id, sound.id);

  const favorite = await call(alice.api, 'stickers.upload', { name: 'One', image: picture(10) });
  await call(alice.api, 'stickers.list');
  await call(alice.api, 'stickers.rename', favorite.id, 'Two');
  await call(bob.api, 'stickers.collect', { id: favorite.id, token: favorite.token, name: 'From alice' });
  const own = await call(alice.api, 'stickerLibrary.createPrivatePack', { name: 'Mine' });
  await call(alice.api, 'stickerLibrary.renamePrivatePack', own.id, 'Still mine');
  await call(alice.api, 'stickerLibrary.addFavoriteToPack', own.id, { favoriteId: favorite.id, name: 'Favorite' });
  const item = await call(alice.api, 'stickerLibrary.addItem', own.id, { name: 'Item', image: picture(20) });
  await call(alice.api, 'stickerLibrary.renameItem', own.id, item.id, 'Other item');
  await call(alice.api, 'stickerLibrary.createSpacePack', space.id);
  await call(alice.api, 'stickerLibrary.get');
  await call(alice.api, 'stickerLibrary.removeItem', own.id, item.id);
  await call(alice.api, 'stickerLibrary.deletePrivatePack', own.id);
  await call(alice.api, 'stickers.remove', favorite.id);

  const pack = await call(alice.api, 'stickerStore.createPack', { name: 'Pack', description: 'Things' });
  const items = [];
  for (const shade of [30, 40, 50]) {
    items.push(await call(alice.api, 'stickerStore.addItem', pack.id, { name: `Item ${shade}`, image: picture(shade) }));
  }
  await call(alice.api, 'stickerStore.reorderItems', pack.id, items.map(({ id }) => id).reverse());
  await call(alice.api, 'stickerStore.updatePack', pack.id, { name: 'Good pack', description: 'Good things' });
  await call(alice.api, 'stickerStore.getCreated', pack.id);
  await call(alice.api, 'stickerStore.listCreated');
  await call(alice.api, 'stickerStore.removeItem', pack.id, items[2].id);
  await call(alice.api, 'stickerStore.submitReview', pack.id);
  await call(alice.api, 'admin.stickerPacks.listReviews');
  await call(alice.api, 'admin.stickerPacks.approve', pack.id);
  await call(alice.api, 'admin.stickerPacks.listAll', { q: 'Good' });
  expect(await call(bob.api, 'stickerStore.listPacks', { q: 'Good' })).toHaveLength(1);
  await call(bob.api, 'stickerStore.getPack', pack.id);
  await call(bob.api, 'stickerStore.install', pack.id);
  await call(bob.api, 'stickerStore.myPacks');
  await call(bob.api, 'stickerStore.uninstall', pack.id);
  await call(alice.api, 'stickerStore.newVersion', pack.id);
  await alice.api.stickerStore.submitReview(pack.id);
  await call(alice.api, 'admin.stickerPacks.reject', pack.id, 'No');
  await call(alice.api, 'admin.stickerPacks.setStatus', pack.id, 'disabled');
  await call(alice.api, 'stickerStore.deletePack', pack.id);

  await call(alice.api, 'gameIcons.upload', { image: picture(60) });
  await call(alice.api, 'gif.enabled');
  await call(alice.api, 'push.config');
});

it('manages bots and webhooks', async () => {
  const { bot, token } = await call(alice.api, 'bots.create', { name: 'Helper' });
  await call(alice.api, 'bots.list');
  await call(alice.api, 'bots.search', 'Help');
  await call(alice.api, 'bots.update', bot.id, { displayName: 'Good helper', bio: 'Helps', requestedPermissions: SEND_AND_HISTORY });
  const second = await call(alice.api, 'bots.createToken', bot.id, { name: 'second' });
  await call(alice.api, 'bots.listTokens', bot.id);
  await call(alice.api, 'bots.revokeToken', bot.id, second.id);
  await call(alice.api, 'bots.addToSpace', bot.id, space.id, SEND_MESSAGES);
  await call(alice.api, 'bots.spaces', bot.id);

  const commands = await fetch(`${stand.origin}/api/bots/@me/commands`, {
    method: 'PUT',
    headers: { authorization: `Bot ${token}`, 'content-type': 'application/json' },
    body: JSON.stringify({ commands: [{ name: 'ping', description: 'Answers' }] }),
  });
  expect(commands.status).toBe(200);
  await call(alice.api, 'commands.forChat', { channelId: text.id });
  expect(await refusal(() => alice.api.commands.invoke({ botId: bot.id, command: 'ping', channelId: text.id }))).toBe('bot_unavailable');
  await call(alice.api, 'bots.regenerateToken', bot.id);
  await call(alice.api, 'bots.removeFromSpace', bot.id, space.id);
  await call(alice.api, 'bots.delete', bot.id);

  const { webhook: hook } = await call(alice.api, 'webhooks.create', text.id, { name: 'Hook' });
  await call(alice.api, 'webhooks.list', text.id);
  await call(alice.api, 'webhooks.update', text.id, hook.id, { name: 'Good hook' });
  await call(alice.api, 'webhooks.rotate', text.id, hook.id);
  await call(alice.api, 'webhooks.delete', text.id, hook.id);
});

it('administers the instance', async () => {
  const streaming = await call(alice.api, 'settings.getStreaming');
  await call(alice.api, 'settings.updateStreaming', streaming);
  const settings = await call(alice.api, 'settings.getInstance');
  await call(alice.api, 'settings.updateInstance', settings);

  const invite = await call(alice.api, 'invites.create', { name: 'Friends', maxUses: 2, expiresAt: Date.now() + HOUR_MS });
  await call(anyone, 'auth.checkInvite', invite.token);
  expect(await call(anyone, 'auth.checkInvite', 'nothing')).toMatchObject({ valid: false });
  await call(alice.api, 'invites.list', 'active');
  await call(alice.api, 'invites.update', invite.id, { name: 'Good friends' });
  await call(alice.api, 'invites.redemptions', invite.id);
  expect(await refusal(() => alice.api.invites.reinstate(invite.id, {}))).toBe('invite_active');
  await call(alice.api, 'invites.revoke', invite.id);
  await call(alice.api, 'invites.reinstate', invite.id, { maxUses: 5 });
  await alice.api.invites.revoke(invite.id);
  await call(alice.api, 'invites.delete', invite.id);

  await call(alice.api, 'admin.storageStats');
  await call(alice.api, 'admin.storageOrphans');
  await call(alice.api, 'admin.storageCleanup', true);
  await call(alice.api, 'admin.cleanupOldMedia', 30, true);
  await call(alice.api, 'admin.cleanupTusSessions', 24, true);
  await call(alice.api, 'admin.diskStatus');
  expect(await refusal(() => alice.api.admin.diskSweep())).toBe('disk_cleanup_disabled');
  const found = await call(alice.api, 'admin.listUsers', { q: 'bob', page: 1, pageSize: 10, role: 'non-admin', joinedAfter: '2020-01-01', joinedBefore: '2100-01-01', sort: 'oldest' });
  expect(found.users).toHaveLength(1);
  await call(alice.api, 'admin.setUserRole', bob.id, true);
  await alice.api.admin.setUserRole(bob.id, false);
  await call(alice.api, 'admin.updateStatus', true);
});

it('takes people, spaces and accounts away', async () => {
  await call(alice.api, 'spaces.ban', space.id, carol.id, 'Because');
  await call(alice.api, 'spaces.getBans', space.id);
  await call(alice.api, 'spaces.unban', space.id, carol.id);
  expect(await refusal(() => alice.api.users.deleteAccount({ password: NEXT_PASSWORD, username: 'alice' }))).toBe('account_deletion_blocked_owned_spaces');
  await call(alice.api, 'spaces.transferOwnership', space.id, bob.id);
  await call(alice.api, 'spaces.removeMember', space.id, alice.id);
  await call(bob.api, 'roles.delete', space.id, role.id);
  await call(bob.api, 'categories.delete', category.id);
  await call(bob.api, 'channels.delete', text.id);
  expect(await refusal(() => alice.api.admin.deleteUser(bob.id))).toBe('user_owns_spaces');
  await call(bob.api, 'spaces.delete', space.id);
  await call(alice.api, 'admin.resetUserPassword', bob.id);
  await call(alice.api, 'admin.deleteUser', bob.id);
  await call(carol.api, 'users.deleteAccount', { password: PASSWORD, username: 'carol' });
});

it('gets the answers that the client declares', () => {
  expect(answers.length).toBeGreaterThan(150);
  expect(mismatches()).toEqual([]);
}, 120_000);
