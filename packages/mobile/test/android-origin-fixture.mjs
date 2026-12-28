import { createServer } from 'node:http';
import { writeFileSync } from 'node:fs';

const marker = process.argv[2];
const sink = 'http://127.0.0.1:38132';

// No server-supplied CSP: the test exercises the Android host's own policy.
createServer((request, response) => {
  if (request.method === 'POST') {
    writeFileSync(marker, 'a document POST reached the selected origin\n');
    response.writeHead(307, { location: `${sink}/cross-origin-target` }).end();
  } else if (request.url === '/redirect') {
    response.writeHead(302, { location: `${sink}/cross-origin-target` }).end();
  } else {
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end(`<!doctype html>
      <title>Android origin checks</title>
      <h1>Android origin checks</h1>
      <form method="post" action="${sink}/cross-origin-target"><button>Try cross-origin POST</button></form>
      <form method="post" action="/post-redirect"><button>Try same-origin POST</button></form>
      <a href="/redirect">Try off-origin redirect</a>
      <iframe title="Untrusted file frame" src="${sink}/frame"></iframe>`);
  }
}).listen(38131, '127.0.0.1');

createServer((request, response) => {
  if (request.url === '/frame') {
    response.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end(`<!doctype html>
      <input type="file" aria-label="Untrusted file selection">`);
  } else if (request.url === '/cross-origin-target') {
    writeFileSync(marker, 'a cross-origin document navigation reached the destination\n');
    response.writeHead(200).end('Unexpected navigation');
  } else {
    response.writeHead(404).end();
  }
}).listen(38132, '127.0.0.1');
