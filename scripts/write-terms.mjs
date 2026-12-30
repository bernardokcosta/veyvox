// Writes TERMS.md and TERMS.pt-BR.md from the texts that the apps show, so that both say the same.
//
// Usage: node scripts/write-terms.mjs
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const ROOT = path.resolve(import.meta.dirname, '..');
const read = (name) => fs.readFileSync(path.join(ROOT, name), 'utf8');

const FILES = {
  'TERMS.md': {
    language: 'en',
    links: '**English** · [Português (Brasil)](TERMS.pt-BR.md)',
    note: 'The app shows this text in 25 languages before anybody signs in. Whoever runs a server can add terms of their own.',
  },
  'TERMS.pt-BR.md': {
    language: 'pt',
    links: '[English](TERMS.md) · **Português (Brasil)**',
    note: 'O aplicativo mostra este texto em 25 idiomas antes de alguém entrar. Quem mantém um servidor pode acrescentar termos próprios.',
  },
};

/** The version and the day that the app shows. */
function edition(language) {
  const [, version] = /VEYVOX_TERMS: u32 = (\d+)/.exec(read('crates/protocol/src/terms.rs'));
  const [, changed] = /CHANGED_MS: i64 = ([\d_]+)/.exec(read('crates/ui/src/terms/documents.rs'));
  const day = new Date(Number(changed.replaceAll('_', '')));
  return { version, date: day.toLocaleDateString(language === 'pt' ? 'pt-BR' : 'en-US', { dateStyle: 'long', timeZone: 'UTC' }) };
}

/** Lines of their own stay such, and a list becomes one. */
function markdown(text) {
  const parts = text.split('\n').map((line) => (line.startsWith('• ') ? `- ${line.slice(2)}` : line));
  return parts.reduce((all, line, index) => {
    const isInList = line.startsWith('- ') && parts[index - 1]?.startsWith('- ');
    return all + (index === 0 ? '' : isInList ? '\n' : '\n\n') + line;
  }, '');
}

/** What stands in the files, by their names. */
export function documents() {
  return Object.fromEntries(Object.entries(FILES).map(([name, { language, links, note }]) => {
    const texts = JSON.parse(read(`crates/locale/texts/${language}/legal.json`));
    const { version, date } = edition(language);
    const chapters = (title, all) => [`## ${title}`, ...Object.values(all).flatMap((chapter) => [`### ${chapter.title}`, markdown(chapter.text)])];
    const blocks = [
      links,
      `# Veyvox: ${texts.title}`,
      texts.version.replace('{{version}}', version).replace('{{date}}', date),
      note,
      ...chapters(texts.documents.termsOfUse, texts.terms),
      ...chapters(texts.documents.privacyPolicy, texts.privacy),
    ];
    return [name, `${blocks.join('\n\n')}\n`];
  }));
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  for (const [name, text] of Object.entries(documents())) {
    fs.writeFileSync(path.join(ROOT, name), text);
  }
}
