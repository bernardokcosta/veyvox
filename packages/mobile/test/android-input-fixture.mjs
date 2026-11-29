import { createServer } from 'node:http';
import { writeFileSync } from 'node:fs';

const marker = process.argv[2];
const user = { id: 'smoke-user', username: 'preview_user', displayName: 'Preview user' };
const server = createServer(async (request, response) => {
  const respond = (status, value) => {
    response.writeHead(status, { 'content-type': 'application/json' });
    response.end(JSON.stringify(value));
  };
  if (request.url === '/api/auth/login' && request.method === 'POST') {
    try {
      const raw = [];
      for await (const chunk of request) raw.push(chunk);
      const { username, password } = JSON.parse(Buffer.concat(raw));
      if (username === user.username && password === 'apk-smoke-text') {
        writeFileSync(marker, 'received the expected Android login inputs\n');
        return respond(200, { user, token: 'disposable-android-fixture' });
      }
    } catch {
      // Return the same refusal for malformed input.
    }
    return respond(400, { code: 'validation_failed' });
  }
  if (request.headers.authorization === 'Bearer disposable-android-fixture') {
    if (['/api/spaces', '/api/dm', '/api/social/friends'].includes(request.url)) return respond(200, []);
    if (request.url === '/api/users/@me') return respond(200, { ...user, isAdmin: false });
  }
  if (request.url === '/api/instance/info') return respond(200, { name: 'Android smoke', version: '1.17.18' });
  return respond(404, { code: 'not_found' });
});
server.listen(0, '127.0.0.1', () => console.log(server.address().port));
