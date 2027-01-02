#!/usr/bin/env node
/**
 * Holds the texts of every language against the English ones and against the code that asks
 * for them. The rules are in docs/systems/localization.md.
 *
 * Usage: node scripts/check-i18n.mjs
 */
import { readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const TEXTS = 'crates/locale/texts';
/** Texts that are the same in another language, all or one by one with the reason. */
const ALLOWED = 'scripts/i18n-allowlist.json';
const SOURCE = 'en';
const FORM = /_(zero|one|two|few|many|other)$/;
/** What the errors of the server are called, and none of them counts anything. */
const ERRORS = 'errors';

/** `{ login: { title: '…' } }` as `[['login.title', '…']]`. */
export function flatten(tree, prefix = '') {
  return Object.entries(tree).flatMap(([key, value]) => {
    const isBranch = value && typeof value === 'object' && !Array.isArray(value);
    return isBranch ? flatten(value, `${prefix}${key}.`) : [[prefix + key, value]];
  });
}

/** The names that an object in a file has twice, of which the first is lost. */
export function repeated(json) {
  const open = [];
  const found = [];
  for (const [token, name, brace] of json.matchAll(/"((?:[^"\\]|\\.)*)"(?=\s*:)|"(?:[^"\\]|\\.)*"|([{}])/g)) {
    if (brace === '{') {
      open.push(new Set());
    } else if (token === '}') {
      open.pop();
    } else if (name !== undefined) {
      if (open.at(-1).has(name)) {
        found.push(name);
      }
      open.at(-1).add(name);
    }
  }
  return found;
}

/** The forms of a text, by what they are forms of. A text without a number has the form ''. */
function families(part, texts) {
  const found = new Map();
  for (const [key, text] of texts) {
    const form = part === ERRORS ? '' : FORM.exec(key)?.[1] ?? '';
    const base = form ? key.slice(0, -form.length - 1) : key;
    found.set(base, (found.get(base) ?? new Map()).set(form, text));
  }
  return found;
}

const names = (text) => [...text.matchAll(/\{\{\s*(\w+)/g)].map(([, name]) => name);
const tags = (text) => [...text.matchAll(/<\/?([A-Za-z][\w-]*)[^>]*>/g)].map(([, tag]) => tag);
const hasLetters = (text) => text.split(/\{\{[^{}]*\}\}|<[^>]*>/).some((part) => /\p{L}/u.test(part));
const differs = (one, other) => new Set(one).symmetricDifference(new Set(other)).size > 0;

/** Whether a form may leave out the number, because it says it in a word. */
function saysNumber(language, form, source) {
  const isWord = form === 'one' && source.has('one') && !names(source.get('one')).includes('count');
  return isWord || (language === 'ar' && ['one', 'two'].includes(form));
}

function checkFamily(language, base, source, target) {
  const forms = [...target.keys()];
  if ([...source.keys()].includes('') !== forms.includes('') || (forms.includes('') && forms.length > 1)) {
    return [`"${base}" has to be one text, or one for every number, as in ${SOURCE}`];
  }
  const findings = [];
  if (!forms.includes('')) {
    const { pluralCategories } = new Intl.PluralRules(language).resolvedOptions();
    const missing = pluralCategories.filter((form) => !target.has(form));
    if (missing.length > 0) {
      findings.push(`"${base}" lacks the forms ${missing.join(', ')}`);
    }
  }
  const all = [...source.values()];
  const wanted = all.flatMap(names);
  for (const [form, text] of target) {
    const isFree = saysNumber(language, form, source);
    const relevant = (list) => list.filter((name) => !isFree || name !== 'count');
    const key = form ? `${base}_${form}` : base;
    if (differs(relevant(names(text)), relevant(wanted))) {
      findings.push(`"${key}" has other placeholders than in ${SOURCE}`);
    }
    if (differs(tags(text), all.flatMap(tags))) {
      findings.push(`"${key}" has other tags than in ${SOURCE}`);
    }
  }
  return findings;
}

/**
 * What is wrong with one part of a language. A text that it lacks is shown in English, so
 * that is nothing wrong. `isAllowed` says whether a text may be the
 * same as in English.
 */
export function checkPart(language, part, source, target, isAllowed = () => false) {
  const findings = target
    .filter(([, text]) => typeof text !== 'string' || !text.trim())
    .map(([key]) => `"${key}" is no text`);
  if (findings.length > 0) {
    return findings;
  }
  const [english, own] = [families(part, source), families(part, target)];
  for (const [base, forms] of own) {
    if (english.has(base)) {
      findings.push(...checkFamily(language, base, english.get(base), forms));
    } else {
      findings.push(`"${base}" is not in ${SOURCE}`);
    }
  }
  if (language !== SOURCE) {
    const same = new Map(source);
    for (const [key, text] of target) {
      if (same.get(key) === text && hasLetters(text) && !isAllowed(key, text)) {
        findings.push(`"${key}" is the same as in ${SOURCE}: ${text}`);
      }
    }
  }
  return findings;
}

/** The keys that some Rust asks for, like `auth:login.title`. Those of errors have no dot. */
export function asked(rust, parts) {
  const key = new RegExp(`"(${ERRORS}:\\w+|(?:${parts.join('|')}):[\\w-]+(?:\\.[\\w-]+)+)"`, 'g');
  return [...rust.matchAll(key)].map(([, found]) => found);
}

/**
 * The texts that no code asks for, neither by name nor by what the name begins with. Each of
 * them would be translated, loaded and kept for nothing.
 */
export function unused(code, part, bases) {
  const asked = [...code.matchAll(new RegExp(`${part}:([\\w.-]+)(\\{?)`, 'g'))];
  const begun = new Set(asked.map(([, name]) => name.replace(/\.$/, '')));
  // `"native:tone{number}"` names all that begin so.
  const starts = asked.filter(([, , isCut]) => isCut).map(([, name]) => name);
  return bases.filter((base) => {
    const names = base.split('.');
    return !names.some((_, index) => begun.has(names.slice(0, index + 1).join('.'))) && !starts.some((start) => base.startsWith(start));
  });
}

/** What asks for texts: the Rust, and the Java of the app for Android. */
function checkUse(root, english) {
  const code = readdirSync(path.join(root, 'crates'), { recursive: true })
    .filter((file) => /\.(rs|java)$/.test(file) && !/[\\/](tests|target)\b/.test(file))
    .map((file) => readFileSync(path.join(root, 'crates', file), 'utf8'))
    .join('\n');
  return [...english]
    // The server says which of these it means.
    .filter(([part]) => part !== ERRORS)
    .flatMap(([part, texts]) => unused(code, part, [...families(part, texts).keys()])
      .map((base) => `${TEXTS}/${SOURCE}/${part}.json: nothing asks for "${base}"`));
}

function rustFiles(root) {
  return readdirSync(path.join(root, 'crates'), { recursive: true })
    .map((file) => `crates/${file.replaceAll('\\', '/')}`)
    // Tests ask for what is not there on purpose.
    .filter((file) => /^crates\/[^/]+\/src\/.*\.rs$/.test(file) && !/tests\b/.test(file));
}

function checkCode(root, english) {
  // Also what a key begins with: some code puts the rest behind it.
  const known = new Set();
  for (const [part, texts] of english) {
    for (const base of families(part, texts).keys()) {
      const names = base.split('.');
      names.forEach((_, index) => known.add(`${part}:${names.slice(0, index + 1).join('.')}`));
    }
  }
  return rustFiles(root).flatMap((file) => {
    const [code] = readFileSync(path.join(root, file), 'utf8').split(/^mod tests \{/m);
    return asked(code, [...english.keys()])
      .filter((key) => !known.has(key))
      .map((key) => `${file}: no text is called "${key}"`);
  });
}

export function check(root) {
  const folder = path.join(root, TEXTS);
  const read = (language, file) => readFileSync(path.join(folder, language, file), 'utf8');
  const allowed = JSON.parse(readFileSync(path.join(root, ALLOWED), 'utf8'));
  const everywhere = new Set(allowed.filter((entry) => typeof entry === 'string'));
  const single = new Set(allowed.filter(({ reason }) => reason)
    .map(({ language, namespace, key, value }) => [language, namespace, key, value].join('\n')));

  const files = readdirSync(path.join(folder, SOURCE)).sort();
  const english = new Map(files.map((file) => [path.basename(file, '.json'), flatten(JSON.parse(read(SOURCE, file)))]));
  const findings = [];
  for (const language of readdirSync(folder).sort()) {
    const own = readdirSync(path.join(folder, language)).sort();
    if (differs(own, files)) {
      findings.push(`${TEXTS}/${language}: other files than ${SOURCE}`);
      continue;
    }
    for (const file of files) {
      const part = path.basename(file, '.json');
      const json = read(language, file);
      const isAllowed = (key, text) => everywhere.has(text) || single.has([language, part, key, text].join('\n'));
      findings.push(...[
        ...repeated(json).map((name) => `"${name}" is there twice`),
        ...checkPart(language, part, english.get(part), flatten(JSON.parse(json)), isAllowed),
      ].map((finding) => `${TEXTS}/${language}/${file}: ${finding}`));
    }
  }
  return [...findings, ...checkCode(root, english), ...checkUse(root, english)];
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const findings = check(path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'));
  console.log(findings.length > 0 ? findings.join('\n') : 'The texts of every language are in order.');
  process.exitCode = findings.length > 0 ? 1 : 0;
}
