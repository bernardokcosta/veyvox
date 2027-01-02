/**
 * Plays the arena without Veyvox: `node examples/games/arena/try.mjs`, after `build.mjs`. Everything is
 * in the page, also the network, see `stand-in.js`.
 */
import { createReadStream, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, normalize } from 'node:path';

const PORT = Number(process.env.PORT ?? 8090);
const here = import.meta.dirname;
const built = join(here, 'dist/bundle/web/rules.wasm');
if (!existsSync(built)) throw new Error('Run build.mjs first.');

const KINDS = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.wasm': 'application/wasm' };
const special = { '/': join(here, 'web/index.html'), '/veyvox.js': join(here, 'stand-in.js'), '/rules.wasm': built };

createServer((request, response) => {
  const { pathname } = new URL(request.url, 'http://localhost');
  const file = special[pathname] ?? join(here, 'web', normalize(pathname));
  const isOurs = file.startsWith(here) && existsSync(file) && KINDS[extname(file)];
  response.writeHead(isOurs ? 200 : 404, { 'content-type': KINDS[extname(file)] ?? 'text/plain', 'cache-control': 'no-store' });
  if (isOurs) createReadStream(file).pipe(response);
  else response.end('Not here');
}).listen(PORT, '127.0.0.1', () => console.log(`http://localhost:${PORT}/?way=20&jitter=4&loss=0`));
