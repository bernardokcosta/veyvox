import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { brokenLinks, eventsInCode, eventsInDocument, routesInCode, routesInDocument, routesInSource } from './documented.mjs';

const ROOT = path.resolve(import.meta.dirname, '..');
const read = (name) => fs.readFileSync(path.join(ROOT, name), 'utf8').replaceAll('\r\n', '\n');
const sorted = (values) => [...values].sort();

test('reads the routes of a router, also those it makes for several kinds', () => {
  const source = `
    Router::new()
        .route("/spaces/{id}", get(open).delete(delete))
        .route(
            "/files/",
            post(create),
        )
        .route("/ws", any(connect))
        .merge(board::<true>("channels"))
        .merge(board::<false>("dm"))
    fn board() { Router::new().route(&format!("/{kind}/{{id}}/pins"), get(list::<IS_CHANNEL>)) }
    #[cfg(test)]
    mod tests { fn t() { Router::new().route("/only-a-test", get(x)) } }`;

  assert.deepEqual(sorted(routesInSource(source)), [
    'DELETE /spaces/:', 'GET /channels/:/pins', 'GET /dm/:/pins', 'GET /spaces/:', 'POST /files', 'WebSocket /ws',
  ]);
});

test('reads the events of an enum with and without fields', () => {
  const source = 'pub enum ClientEvent {\n    /// Why.\n    Auth {\n        token: String,\n    },\n    VoiceLeave {},\n    Ready(Box<Ready>),\n    Pong,\n}\nenum Other {\n    Not,\n}';

  assert.deepEqual(sorted(eventsInCode(source, 'ClientEvent')), ['auth', 'pong', 'ready', 'voice_leave']);
});

test('api.md lists the routes the server has', () => {
  assert.deepEqual(sorted(routesInDocument(read('docs/systems/api.md'))), sorted(routesInCode(ROOT)));
});

test('websocket.md lists the events there are', () => {
  const [document, code] = [read('docs/systems/websocket.md'), read('crates/protocol/src/event.rs')];

  assert.deepEqual(sorted(eventsInDocument(document, 'What clients say')), sorted(eventsInCode(code, 'ClientEvent')));
  assert.deepEqual(sorted(eventsInDocument(document, 'What the server says')), sorted(eventsInCode(code, 'ServerEvent')));
});

test('the links of the documents lead somewhere', () => {
  const documents = ['docs', 'docs/systems', 'docs/decisions'].flatMap((directory) =>
    fs.readdirSync(path.join(ROOT, directory)).filter((name) => name.endsWith('.md')).map((name) => `${directory}/${name}`));

  const broken = ['README.md', 'README.pt-BR.md', 'AGENTS.md', 'CONTRIBUTING.md', 'SECURITY.md', ...documents].filter((name) => fs.existsSync(path.join(ROOT, name)))
    .flatMap((name) => brokenLinks(path.join(ROOT, name)).map((target) => `${name}: ${target}`));

  assert.deepEqual(broken, []);
});
