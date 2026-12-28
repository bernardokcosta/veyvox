// What the server can do according to its code, and according to its documents.
// `scripts/server-docs.test.mjs` compares the two.
import fs from 'node:fs';
import path from 'node:path';

const METHODS = ['get', 'post', 'put', 'patch', 'delete', 'head'];

function rustFiles(directory) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      return rustFiles(full);
    }
    return entry.name.endsWith('.rs') ? [full] : [];
  });
}

/** The text between a bracket and the one that closes it. `start` is after the first. */
function inside(source, start, open, close) {
  let depth = 1;
  let end = start;
  while (depth > 0 && end < source.length) {
    if (source[end] === open) {
      depth += 1;
    } else if (source[end] === close) {
      depth -= 1;
    }
    end += 1;
  }
  return source.slice(start, end - 1);
}

/** Paths are compared without the names of their parameters. */
const withoutNames = (route) => route.replace(/\{\w+\}|:\w+/g, ':').replace(/(.)\/$/, '$1');

/** `GET /spaces/:` and so on, from the routers in one Rust file. */
export function routesInSource(source) {
  const code = source.split('#[cfg(test)]')[0];
  const kinds = [...code.matchAll(/\.merge\(\w+::<\w+>\("(\w+)"\)\)/g)].map((match) => match[1]);

  return [...code.matchAll(/\.route\(/g)].flatMap((match) => {
    const call = inside(code, match.index + match[0].length, '(', ')');
    const route = /"([^"]+)"/.exec(call)[1];
    const handlers = call.slice(call.indexOf(route) + route.length + 1);
    const methods = /\bany\(/.test(handlers)
      ? ['WebSocket']
      : METHODS.filter((method) => new RegExp(`\\b${method}\\(`).test(handlers)).map((method) => method.toUpperCase());

    // A router that is made for several kinds of things writes its paths with `format!`.
    const paths = call.includes('format!')
      ? kinds.map((kind) => route.replace('{kind}', kind).replaceAll('{{', '{').replaceAll('}}', '}'))
      : [route];
    return paths.flatMap((one) => methods.map((method) => `${method} ${withoutNames(one)}`));
  });
}

/** The same from every router of the server. */
export function routesInCode(root) {
  const files = rustFiles(path.join(root, 'crates/server/src/http'));
  return new Set(files.flatMap((file) => routesInSource(fs.readFileSync(file, 'utf8'))));
}

/** The same from the tables `| path | methods | what |` of a document. */
export function routesInDocument(text) {
  return new Set([...text.matchAll(/^\| `(\/[^`]*)` \| ([A-Z ]+|WebSocket) \|/gm)].flatMap(([, route, methods]) => methods.split(' ').map((method) => `${method} ${withoutNames(route)}`)));
}

/** The events of an enum, by their names on the wire. */
export function eventsInCode(source, name) {
  const start = source.indexOf(`pub enum ${name} {`);
  const variants = inside(source, source.indexOf('{', start) + 1, '{', '}');
  return new Set([...variants.matchAll(/^ {4}([A-Z]\w*)/gm)].map((match) => match[1].replace(/(?<=.)[A-Z]/g, (letter) => `_${letter}`).toLowerCase()));
}

/** The events in the first column of the tables in one section of a document. */
export function eventsInDocument(text, heading) {
  const [, section] = text.split(`\n## ${heading}\n`);
  return new Set([...section.split('\n## ')[0].matchAll(/^\| `([a-z_]+)` \|/gm)].map((match) => match[1]));
}

/** The anchors GitHub makes of the headings of a document. */
function anchorsOf(text) {
  const headings = [...text.replace(/^```[\s\S]*?^```/gm, '').matchAll(/^#{1,6}\s+(.+)$/gm)].map((match) => match[1]);
  return new Set(headings.map((heading) => heading.toLowerCase().replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[^\p{L}\p{N}_\s-]/gu, '').trim().replace(/\s/g, '-')));
}

/** The links of a document that lead nowhere. */
export function brokenLinks(file) {
  const text = fs.readFileSync(file, 'utf8').replace(/^```[\s\S]*?^```/gm, '').replace(/`[^`\n]*`/g, '');
  const targets = [...text.matchAll(/\]\(([^)\s]+)\)/g)].map((match) => match[1]);
  return targets.filter((target) => {
    if (/^[a-z]+:/i.test(target)) {
      return false;
    }
    const [relative, anchor] = target.split('#');
    const linked = relative ? path.resolve(path.dirname(file), relative) : file;
    if (!fs.existsSync(linked)) {
      return true;
    }
    return Boolean(anchor) && linked.endsWith('.md') && !anchorsOf(fs.readFileSync(linked, 'utf8')).has(decodeURIComponent(anchor));
  });
}
