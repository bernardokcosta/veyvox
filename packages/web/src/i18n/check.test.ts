import { describe, it, expect } from 'vitest';
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { createInstance } from 'i18next';
import {
  checkParity,
  checkPlaceholders,
  checkPluralForms,
  requiredPluralForms,
  checkCountWithoutPlural,
  checkUntranslated,
  checkDirectIntl,
  checkErrorCodes,
  readErrorCodes,
  checkLiteralStrings,
  checkMarkup,
  listLiteralStringFiles,
  runAllChecks,
} from '../../../../scripts/i18n/check.mjs';

type Finding = { rule: string; file: string; line?: number; message: string };

/** Build a throwaway repo root with the layout the checks expect. */
function makeRoot(files: Record<string, string | object>): string {
  const root = mkdtempSync(path.join(tmpdir(), 'i18n-check-'));
  for (const [rel, content] of Object.entries(files)) {
    const abs = path.join(root, rel);
    mkdirSync(path.dirname(abs), { recursive: true });
    writeFileSync(abs, typeof content === 'string' ? content : JSON.stringify(content, null, 2) + '\n');
  }
  return root;
}

const locale = (lng: string, ns: string) => `packages/web/src/locales/${lng}/${ns}.json`;

describe('parity', () => {
  it('reports a key missing from a language and a key only in a language', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { a: 'A', b: 'B' },
      [locale('ru', 'common')]: { a: 'А', c: 'В' },
    });
    const findings = checkParity(root, { strict: true }) as Finding[];
    expect(findings.map((f) => f.message)).toEqual(expect.arrayContaining([
      expect.stringContaining('b'),
      expect.stringContaining('c'),
    ]));
    expect(findings.every((f) => f.rule === 'parity')).toBe(true);
  });

  it('treats plural forms as one key family', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { files_one: '{{count}} file', files_other: '{{count}} files' },
      [locale('ru', 'common')]: { files_one: 'a', files_few: 'b', files_many: 'c', files_other: 'd' },
    });
    expect(checkParity(root)).toEqual([]);
  });

  it('reports a namespace file missing from a language', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { a: 'A' },
      [locale('en', 'errors')]: { generic: 'x' },
      [locale('ru', 'common')]: { a: 'А' },
    });
    const findings = checkParity(root, { strict: true }) as Finding[];
    expect(findings).toHaveLength(1);
    expect(findings[0]!.message).toContain('errors');
  });
});

describe('placeholders', () => {
  it('reports a placeholder set that differs between languages', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { greet: 'Hi {{name}}' },
      [locale('de', 'common')]: { greet: 'Hallo {{nam}}' },
    });
    const findings = checkPlaceholders(root) as Finding[];
    expect(findings).toHaveLength(1);
    expect(findings[0]!.rule).toBe('placeholders');
    expect(findings[0]!.message).toContain('greet');
  });

  it('compares the union of forms for a plural family', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { n_one: 'one {{count}}', n_other: '{{count}} things' },
      [locale('ru', 'common')]: { n_one: '{{count}} а', n_few: '{{count}} б', n_many: '{{count}} в', n_other: '{{count}} г' },
    });
    expect(checkPlaceholders(root)).toEqual([]);
  });

  it('does not hide a broken form behind the union of a family', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { n_one: '{{name}} has {{count}} file', n_other: '{{name}} has {{count}} files' },
      [locale('de', 'common')]: { n_one: '{{name}}', n_other: '{{count}} Dateien' },
    });
    expect(checkPlaceholders(root)).not.toEqual([]);
  });
});

describe('future-safe validation and explicit completion', () => {
  function fixture(extra: Record<string, string | object> = {}) {
    return makeRoot({
      [locale('en', 'common')]: { added: 'A new feature' },
      [locale('en', 'errors')]: { generic: 'Something went wrong' },
      [locale('de', 'common')]: {},
      ...extra,
    });
  }

  it('allows English-only keys and namespaces normally but reports strict coverage debt', () => {
    const root = fixture();
    expect(runAllChecks(root)).toEqual([]);
    expect(runAllChecks(root, { strict: true })).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'parity' })]));
  });

  it('finds a registered language missing its entire directory', () => {
    const root = fixture({ 'packages/web/src/i18n/languages.ts': "export const supportedLanguages = [{code:'en',nativeName:'English',dir:'ltr',released:true},{code:'de',nativeName:'Deutsch',dir:'ltr',released:true},{code:'fr',nativeName:'Français',dir:'ltr',released:false}] as const;" });
    expect(runAllChecks(root, { strict: true }).some((f: Finding) => f.file.includes('/fr/'))).toBe(true);
  });

  it('never hides invalid supplied data behind a locale filter', () => {
    const root = fixture({ [locale('fr', 'common')]: { added: '{{wrong}}' } });
    expect(runAllChecks(root, { strict: true, locales: ['en', 'de'] })).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'placeholders', file: locale('fr', 'common') })]));
  });

  it.each([null, 12, ['a'], '   '])('rejects invalid catalog leaf %j', value => {
    const root = fixture({ [locale('en', 'common')]: { added: value } });
    expect(runAllChecks(root).some((f: Finding) => f.rule === 'catalog-value')).toBe(true);
  });

  it.each([{}, { actions: {} }])('allows omitted copy in an empty target namespace or branch: %j', async target => {
    const source = { actions: { save: 'Save changes' } };
    const root = fixture({ [locale('en', 'common')]: source, [locale('pt', 'common')]: target });
    expect(runAllChecks(root)).toEqual([]);
    const instance = createInstance();
    await instance.init({ lng: 'pt', fallbackLng: 'en', ns: ['common'], defaultNS: 'common', resources: { en: { common: source }, pt: { common: target } } });
    expect(instance.t('actions.save')).toBe('Save changes');
  });

  it('rejects a provided empty object that blocks the real English string fallback', async () => {
    const source = { actions: { save: 'Save changes' } };
    const target = { actions: { save: {} } };
    const root = fixture({ [locale('en', 'common')]: source, [locale('pt', 'common')]: target });
    const instance = createInstance();
    await instance.init({ lng: 'pt', fallbackLng: 'en', ns: ['common'], defaultNS: 'common', resources: { en: { common: source }, pt: { common: target } } });
    expect(instance.t('actions.save')).not.toBe('Save changes');
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([
      expect.objectContaining({ rule: 'catalog-value', file: locale('pt', 'common'), message: expect.stringContaining('actions.save') }),
    ]));
  });

  it('rejects a supplied empty plural form even when English has no matching category', () => {
    const root = fixture({
      [locale('en', 'common')]: { files_one: '{{count}} file', files_other: '{{count}} files' },
      [locale('ar', 'common')]: { files_two: {} },
    });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([
      expect.objectContaining({ rule: 'catalog-value', file: locale('ar', 'common'), message: expect.stringContaining('files_two') }),
    ]));
  });

  it('does not hide an invalid object leaf behind empty descendants', () => {
    const root = fixture({
      [locale('en', 'common')]: { actions: { save: 'Save changes' } },
      [locale('pt', 'common')]: { actions: { save: { unused: {} } } },
    });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([
      expect.objectContaining({ rule: 'catalog-value', file: locale('pt', 'common'), message: expect.stringContaining('actions.save') }),
    ]));
  });

  it('rejects empty nested English copy while allowing a genuinely empty namespace', () => {
    const root = fixture({ [locale('en', 'common')]: { actions: { save: {} } } });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([
      expect.objectContaining({ rule: 'catalog-value', file: locale('en', 'common') }),
    ]));
    expect(runAllChecks(fixture({ [locale('en', 'common')]: {} }))).toEqual([]);
  });

  it('reports malformed JSON without hiding other findings or throwing', () => {
    const root = fixture({ [locale('de', 'common')]: '{broken' });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'catalog-value', file: locale('de', 'common') })]));
  });

  it('rejects duplicate JSON keys instead of silently losing catalog values', () => {
    const root = fixture({ [locale('en', 'common')]: '{"app":{"description":"Description"},"app":{"loading":"Loading"}}' });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'catalog-value' })]));
  });

  it('keeps target-only keys and missing English error codes fatal', () => {
    const root = fixture({ [locale('de', 'common')]: { extra: 'Zusatz' }, 'packages/shared/src/protocol/types.ts': "export const ERROR_CODES = ['new_error'] as const;" });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'parity' }), expect.objectContaining({ rule: 'error-code-missing' })]));
  });

  it('rejects mixed plain/plural shapes and a broken wrapper in one form', () => {
    const root = fixture({
      [locale('en', 'common')]: { n: 'Plain', n_one: '<actionLink>One</actionLink>', n_other: '<actionLink>Many</actionLink>' },
      [locale('de', 'common')]: { n_one: 'Eins', n_other: '<actionLink>Viele</actionLink>' },
    });
    expect(runAllChecks(root)).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'plural-forms' }), expect.objectContaining({ rule: 'markup' })]));
  });

  it('allows only an exact scoped shared term, never another key with the same prose', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { version: 'Version', elsewhere: 'Version' },
      [locale('de', 'common')]: { version: 'Version', elsewhere: 'Version' },
    });
    const findings = checkUntranslated(root, { allowlist: [{ language: 'de', namespace: 'common', key: 'version', value: 'Version', reason: 'Same German term' }] });
    expect(findings).toHaveLength(1);
    expect(findings[0]!.message).toContain('elsewhere');
  });
});

describe('plural-forms', () => {
  it('reports a Russian family without the few and many forms', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { n_one: 'a', n_other: 'b' },
      [locale('ru', 'common')]: { n_one: 'а', n_other: 'б' },
    });
    const findings = checkPluralForms(root) as Finding[];
    expect(findings.map((f) => f.message).join(' ')).toMatch(/few/);
    expect(findings.map((f) => f.message).join(' ')).toMatch(/many/);
    expect(findings.every((f) => f.rule === 'plural-forms')).toBe(true);
  });

  it('passes when every language has its categories', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { n_one: 'a', n_other: 'b' },
      [locale('de', 'common')]: { n_one: 'a', n_other: 'b' },
      [locale('ru', 'common')]: { n_one: 'а', n_few: 'б', n_many: 'в', n_other: 'г' },
      [locale('zh', 'common')]: { n_other: '个' },
    });
    expect(checkPluralForms(root)).toEqual([]);
  });

  it('takes the categories from Intl.PluralRules, so a language with only "other" needs no "one"', () => {
    expect(requiredPluralForms('zh')).toEqual(['other']);
    expect(requiredPluralForms('ru')).toEqual(['few', 'many', 'one', 'other']);
    expect(requiredPluralForms('de-AT')).toEqual(['one', 'other']);
    expect(requiredPluralForms('ja')).toEqual(['other']);
  });

  it('reports a catalog directory whose code Intl cannot pluralize, once, instead of guessing', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { n_one: 'a', n_other: 'b', m_one: 'c', m_other: 'd' },
      [locale('xx', 'common')]: { n_one: 'a', n_other: 'b', m_one: 'c', m_other: 'd' },
    });
    const findings = checkPluralForms(root) as Finding[];
    expect(findings).toHaveLength(1);
    expect(findings[0]).toMatchObject({ rule: 'plural-forms', file: 'packages/web/src/locales/xx' });
    expect(findings[0].message).toMatch(/Intl\.PluralRules/);
    expect(requiredPluralForms('_draft')).toBeNull();
  });
});

describe('count-without-plural', () => {
  it('reports count passed to a key that has no plural family', () => {
    const root = makeRoot({
      [locale('en', 'settings')]: { storage: { deleted: 'Deleted {{count}} files' } },
      'packages/web/src/components/A.tsx': [
        "import { useTranslation } from 'react-i18next';",
        "export function A() { const { t } = useTranslation('settings');",
        "return <p>{t('storage.deleted', { count: 3 })}</p>; }",
      ].join('\n'),
    });
    const findings = checkCountWithoutPlural(root) as Finding[];
    expect(findings).toHaveLength(1);
    expect(findings[0]).toMatchObject({ rule: 'count-without-plural', file: 'packages/web/src/components/A.tsx', line: 3 });
  });

  it('passes when the key is a plural family, including with an explicit namespace prefix', () => {
    const root = makeRoot({
      [locale('en', 'settings')]: { storage: { deleted_one: 'x', deleted_other: 'y' } },
      [locale('en', 'common')]: { items_one: 'x', items_other: 'y' },
      'packages/web/src/components/A.tsx': [
        "const { t } = useTranslation(['settings', 'common']);",
        "t('storage.deleted', { count: n });",
        "i18n.t('common:items', { count: n });",
      ].join('\n'),
    });
    expect(checkCountWithoutPlural(root)).toEqual([]);
  });
});

describe('untranslated', () => {
  it('reports a value identical to English', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { save: 'Save' },
      [locale('de', 'common')]: { save: 'Save' },
    });
    const findings = checkUntranslated(root, { allowlist: [] }) as Finding[];
    expect(findings).toHaveLength(1);
    expect(findings[0]).toMatchObject({ rule: 'untranslated', file: locale('de', 'common') });
  });

  it('allows placeholder-only values and allowlisted words', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { counter: '{{used}}/{{max}}', hex: '#hex', brand: 'Veyvox', ok: 'OK' },
      [locale('de', 'common')]: { counter: '{{used}}/{{max}}', hex: '#hex', brand: 'Veyvox', ok: 'OK' },
    });
    expect(checkUntranslated(root, { allowlist: ['Veyvox', 'OK', '#hex'] })).toEqual([]);
  });

  it('reads the allowlist file from the root when no list is given', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { brand: 'Veyvox' },
      [locale('de', 'common')]: { brand: 'Veyvox' },
      'scripts/i18n-allowlist.json': ['Veyvox'],
    });
    expect(checkUntranslated(root)).toEqual([]);
  });
});

describe('direct-intl', () => {
  it('reports toLocale* and Intl.* outside the formatters module and outside tests', () => {
    const root = makeRoot({
      'packages/web/src/components/M.tsx': "const s = new Date(t).toLocaleDateString();\nconst n = new Intl.NumberFormat('en');",
      'packages/web/src/i18n/formatters.ts': "new Intl.DateTimeFormat('en');",
      'packages/web/src/i18n/formatters.test.ts': "d.toLocaleString();",
    });
    const findings = checkDirectIntl(root) as Finding[];
    expect(findings).toHaveLength(2);
    expect(findings.map((f) => f.line).sort()).toEqual([1, 2]);
    expect(findings.every((f) => f.file === 'packages/web/src/components/M.tsx')).toBe(true);
  });
});

describe('error-code-missing', () => {
  const errorsTs = "export const ERROR_CODES = [\n  'not_found',\n  'recipient_deleted',\n] as const;\n";

  it('reports a shared code with no English entry, and a missing generic key', () => {
    const root = makeRoot({
      'packages/shared/src/protocol/types.ts': errorsTs,
      [locale('en', 'errors')]: { not_found: 'x' },
    });
    const findings = checkErrorCodes(root) as Finding[];
    expect(findings.map((f) => f.message).join(' ')).toMatch(/recipient_deleted/);
    expect(findings.map((f) => f.message).join(' ')).toMatch(/generic/);
    expect(findings.every((f) => f.rule === 'error-code-missing')).toBe(true);
  });

  it('passes when every code and generic have entries', () => {
    const root = makeRoot({
      'packages/shared/src/protocol/types.ts': errorsTs,
      [locale('en', 'errors')]: { generic: 'g', not_found: 'x', recipient_deleted: 'y' },
    });
    expect(checkErrorCodes(root)).toEqual([]);
  });

  // An apostrophe in a comment inside the array used to desynchronise every
  // quote pair after it, turning the whole rest of the file into "codes".
  it('reads codes past a comment carrying an apostrophe', () => {
    const commented = [
      'export const ERROR_CODES = [',
      "  // the user's home instance issues it, and a \"quoted\" word too",
      "  'not_found',",
      "  /* the account's own password */",
      "  'recipient_deleted',",
      '] as const;',
      '',
    ].join('\n');
    const root = makeRoot({
      'packages/shared/src/protocol/types.ts': commented,
      [locale('en', 'errors')]: { generic: 'g', not_found: 'x', recipient_deleted: 'y' },
    });
    expect(readErrorCodes(root)).toEqual(['not_found', 'recipient_deleted']);
    expect(checkErrorCodes(root)).toEqual([]);
  });
});

describe('an error code that ends like a plural form', () => {
  const catalogs = { [locale('en', 'errors')]: { uses_too_few: 'x' } };

  it('is not taken for one', () => {
    const root = makeRoot({ ...catalogs, 'packages/shared/src/protocol/types.ts': "export const ERROR_CODES = ['uses_too_few'] as const;" });
    expect(checkPluralForms(root)).toEqual([]);
  });

  it('is one when it is no code', () => {
    expect(checkPluralForms(makeRoot(catalogs))).toHaveLength(1);
  });
});

describe('literal-string', () => {
  const dirty = [
    'export function P({ n }: { n: number }) {',
    '  const addToast = (m: string) => m;',
    '  return (',
    '    <div title="Hover me">',
    '      <button onClick={() => addToast("Saved")}>Save changes</button>',
    '      <input placeholder="Type here" />',
    '      <span>{n}/190</span>',
    '      <span>@{n}</span>',
    '      <b>&amp;</b>',
    '      {/* i18n-check: allow-literal */}',
    '      <code>RNNoise</code>',
    '    </div>',
    '  );',
    '}',
  ].join('\n');

  it('checks TypeScript hook/helper toasts and custom Tooltip content too', () => {
    const root = makeRoot({
      'packages/web/src/utils/feedback.ts': "useUIStore.getState().addToast('Copied image link', 'info');",
      'packages/web/src/components/Hint.tsx': 'export function Hint(){ return <Tooltip content="Cannot relay messages" />; }',
    });
    const findings = checkLiteralStrings(root, { pending: [] }) as Finding[];
    expect(findings.map(f => f.file).sort()).toEqual(['packages/web/src/components/Hint.tsx', 'packages/web/src/utils/feedback.ts']);
  });

  it('checks literal labels in discriminated context-menu entries', () => {
    const root = makeRoot({ 'packages/web/src/utils/menu.ts': "const entries = [{ type: 'checkbox', key: 'mute-user', label: 'Mute User' }];" });
    expect(checkLiteralStrings(root, { pending: [] })).toEqual(expect.arrayContaining([expect.objectContaining({ rule: 'literal-string' })]));
  });

  it('reports JSX text, attribute strings and toast literals, honouring the allow comment', () => {
    const root = makeRoot({ 'packages/web/src/components/P.tsx': dirty });
    const findings = checkLiteralStrings(root, { pending: [] }) as Finding[];
    const lines = findings.map((f) => f.line).sort((a, b) => (a ?? 0) - (b ?? 0));
    expect(lines).toEqual([4, 5, 5, 6]);
    expect(findings.every((f) => f.rule === 'literal-string')).toBe(true);
  });

  it('skips files on the pending list and test files', () => {
    const root = makeRoot({
      'packages/web/src/components/P.tsx': dirty,
      'packages/web/src/components/P.test.tsx': dirty,
    });
    expect(checkLiteralStrings(root, { pending: ['packages/web/src/components/P.tsx'] })).toEqual([]);
  });

  it('reads the pending list from the root when none is given', () => {
    const root = makeRoot({
      'packages/web/src/components/P.tsx': dirty,
      'scripts/i18n-pending.txt': '# files not yet swept\npackages/web/src/components/P.tsx\n',
    });
    expect(checkLiteralStrings(root)).toEqual([]);
  });

  it('passes a converted component', () => {
    const clean = [
      "const { t } = useTranslation('settings');",
      'const ref = useRef<HTMLDivElement>(null); const [n, setN] = useState<number | null>(null);',
      'const list = useMemo<Array<string>>(() => [], []);',
      'return (',
      '  <div title={t("a")}>',
      '    <button onClick={() => addToast(t("b"), "success")}>{t("c")}</button>',
      '    <input placeholder={t("d")} className="input-standard w-full" />',
      '    <span className="text-xs">{bio.length}/{max}</span>',
      '    <span>⚠</span>',
      '    <span> {user.name} </span>',
      '    {ready ? (',
      '      <div>{t("e")}</div>',
      "    ) : permState === 'granted' && !supportsSinkId ? (",
      '      <div>{t("f")}</div>',
      '    ) : null}',
      '  </div>',
      ');',
    ].join('\n');
    const root = makeRoot({ 'packages/web/src/components/C.tsx': clean });
    expect(checkLiteralStrings(root, { pending: [] })).toEqual([]);
  });

  it('reads text inside conditional JSX and computed attributes (#328)', () => {
    // The regex scan treated a `{...}` block as opaque, so everything inside
    // `{ready ? (...) : (...)}` and every `attr={...}` went unread.
    const hidden = [
      'export function E({ ready, x, n }: { ready: boolean; x: string | null; n: number }) {',
      '  return (',
      '    <div>',
      '      {ready ? (',
      '        <button aria-label={`Load ${x}`} title={x ?? "Embed"}>',
      '          <svg />',
      '          Click to load',
      '        </button>',
      '      ) : null}',
      '      <p title={ready ? "Leave Group DM" : "Close DM"}>{n} connected</p>',
      '      <p>{ready ? "Open" : t("closed")}</p>',
      '    </div>',
      '  );',
      '}',
    ].join('\n');
    const root = makeRoot({ 'packages/web/src/components/E.tsx': hidden });
    const findings = checkLiteralStrings(root, { pending: [] }) as Finding[];
    expect(findings.map((f) => f.line).sort((a, b) => (a ?? 0) - (b ?? 0))).toEqual([5, 5, 7, 10, 10, 10, 11]);
  });

  it('reads toast literals passed through a store as well as a bare addToast', () => {
    const toasts = [
      'export function S({ n }: { n: number }) {',
      '  const store = useUIStore();',
      '  useUIStore.getState().addToast("Copied", "success");',
      '  store.addToast(`Saved ${n}`, "success");',
      '  store?.addToast(n > 1 ? "Many" : t("one"));',
      '  store.addToast(t("ok"));',
      '  return null;',
      '}',
    ].join('\n');
    const root = makeRoot({ 'packages/web/src/components/S.tsx': toasts });
    const findings = checkLiteralStrings(root, { pending: [] }) as Finding[];
    expect(findings.map((f) => f.line).sort((a, b) => (a ?? 0) - (b ?? 0))).toEqual([3, 4, 5]);
  });

  it('does not read conditions, keys passed to functions or class names as text', () => {
    const clean = [
      'export function K({ kind, a }: { kind: string; a: boolean }) {',
      '  return (',
      '    <div className="text-sm text-txt-primary" title={kind === "approve" ? t("x.approve") : t("x.deny")}>',
      '      {a && <span aria-label={t("y", { name: "Mira" })}>{format("short")}</span>}',
      '      <img alt="" />',
      '    </div>',
      '  );',
      '}',
    ].join('\n');
    const root = makeRoot({ 'packages/web/src/components/K.tsx': clean });
    expect(checkLiteralStrings(root, { pending: [] })).toEqual([]);
  });

  it('lists every file with literals regardless of the pending list', () => {
    const root = makeRoot({
      'packages/web/src/components/P.tsx': dirty,
      'packages/web/src/components/Q.tsx': 'const x = 1;',
    });
    expect(listLiteralStringFiles(root)).toEqual(['packages/web/src/components/P.tsx']);
  });
});

describe('markup', () => {
  it('reports a paired HTML void tag used as a Trans component wrapper', () => {
    const root = makeRoot({
      [locale('en', 'auth')]: { prompt: 'No account? <link>Register</link>' },
      [locale('de', 'auth')]: { prompt: 'Kein Konto? <link>Registrieren</link>' },
    });
    const findings = checkMarkup(root) as Finding[];
    expect(findings).toHaveLength(2);
    expect(findings.every((f) => f.rule === 'markup')).toBe(true);
    expect(findings.every((f) => f.message.includes('HTML void tag <link>'))).toBe(true);
  });

  it('reports markup that differs between languages', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { greeting: 'Hello <strong>{{name}}</strong>' },
      [locale('ru', 'common')]: { greeting: 'Привет, {{name}}' },
    });
    const findings = checkMarkup(root) as Finding[];
    expect(findings).toHaveLength(1);
    expect(findings[0]).toMatchObject({ rule: 'markup', file: locale('ru', 'common') });
    expect(findings[0]!.message).toContain('<strong>');
  });

  it('allows safe component wrappers and self-closing basic HTML tags', () => {
    const root = makeRoot({
      [locale('en', 'common')]: { prompt: 'First<br/>Then <actionLink>continue</actionLink> or <Link>leave</Link>' },
      [locale('de', 'common')]: { prompt: 'Zuerst<br/>Dann <actionLink>weiter</actionLink> oder <Link>gehen</Link>' },
    });
    expect(checkMarkup(root)).toEqual([]);
  });
});

describe('runAllChecks', () => {
  it('returns findings from every rule against one root', () => {
    const root = makeRoot({
      'packages/shared/src/protocol/types.ts': "export const ERROR_CODES = ['x'] as const;",
      [locale('en', 'errors')]: { generic: 'g', x: 'X' },
      [locale('de', 'errors')]: { generic: 'h', x: 'Y' },
      [locale('en', 'common')]: { a: 'A' },
      [locale('de', 'common')]: { a: 'A' },
      'packages/web/src/components/M.tsx': 'const s = d.toLocaleString();',
    });
    const findings = runAllChecks(root, { allowlist: [], pending: [] }) as Finding[];
    expect(new Set(findings.map((f) => f.rule))).toEqual(new Set(['untranslated', 'direct-intl']));
  });
});
