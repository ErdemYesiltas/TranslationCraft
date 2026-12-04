process.env.TZ = 'UTC';
import i18next from 'i18next';
import ICU from 'i18next-icu';
import { parse } from '@formatjs/icu-messageformat-parser';
import { readFileSync, writeFileSync } from 'node:fs';

const dir = new URL('../crates/core/tests/oracle/', import.meta.url);
const cases = JSON.parse(readFileSync(new URL('cases.json', dir), 'utf8'));

const text = (v, d) => (typeof v === 'string' && v !== '' ? v : d);
const sep = (v, d) => (v === false ? false : text(v, d));

function initOf(raw = {}, source) {
  const i = raw.interpolation ?? {};
  return {
    lng: source,
    fallbackLng: raw.fallbackLng ?? source,
    keySeparator: sep(raw.keySeparator, '.'),
    nsSeparator: sep(raw.nsSeparator, ':'),
    pluralSeparator: text(raw.pluralSeparator, '_'),
    contextSeparator: text(raw.contextSeparator, '_'),
    interpolation: {
      prefix: text(i.prefix, '{{'),
      suffix: text(i.suffix, '}}'),
      unescapePrefix: text(i.unescapePrefix, '-'),
      formatSeparator: text(i.formatSeparator, ','),
      nestingPrefix: text(i.nestingPrefix, '$t('),
      nestingSuffix: text(i.nestingSuffix, ')'),
      nestingOptionsSeparator: text(i.nestingOptionsSeparator, ','),
      escapeValue: false,
    },
    initAsync: false,
    returnEmptyString: false,
    resources: {},
  };
}

const run = (cases) => cases.map((c) => {
  const ns = [...new Set(c.files.map((f) => f.ns))];
  const engine = i18next.createInstance();
  if (c.options?.icu) engine.use(ICU);
  void engine.init({ ...initOf(c.options, c.source), ns, defaultNS: ns[0] ?? 'translation', debug: false });
  const code = (l) => engine.services.languageUtils.formatLanguageCode(l);
  for (const f of c.files) engine.addResourceBundle(code(f.lng), f.ns, f.table, true, true);
  const nsSep = engine.options.nsSeparator;
  const calls = (c.calls ?? []).map(({ lng, ns, key, values = {} }) => {
    const whole = nsSep && key.includes(nsSep) ? { nsSeparator: false } : {};
    const r = engine.t(key, { ...values, ...whole, lng, ns });
    return typeof r === 'string' ? r : JSON.stringify(r);
  });
  const hierarchy = (c.hierarchy ?? []).map((l) => engine.services.languageUtils.toResolveHierarchy(l));
  return { name: c.name, calls, hierarchy };
});

const roundtrip = JSON.parse(readFileSync(new URL('roundtrip.json', dir), 'utf8')).map((text) => {
  const indent = /\n([ \t]+)\S/.exec(text)?.[1] ?? '  ';
  return JSON.stringify(JSON.parse(text.replace(/^\uFEFF/, '')), null, indent) + (text.endsWith('\n') ? '\n' : '');
});
writeFileSync(new URL('roundtrip.expected.json', dir), JSON.stringify(roundtrip, null, 2) + '\n');

const out = run(cases);
writeFileSync(new URL('expected.json', dir), JSON.stringify(out, null, 2) + '\n');
const formats = run(JSON.parse(readFileSync(new URL('formats.json', dir), 'utf8')));
writeFileSync(new URL('formats.expected.json', dir), JSON.stringify(formats, null, 2) + '\n');
// Each message: whether i18next-icu's parser takes it, and the arguments it holds.
const style = (s) => (s == null ? '' : typeof s === 'string' ? s : '::' + (s.tokens ? s.tokens.map((t) => [t.stem, ...t.options].join('/')).join(' ') : s.pattern));
const argsOf = (els, out = new Set()) => {
  for (const el of els) {
    if (el.type === 1) out.add(el.value);
    if (el.type === 2) out.add(`${el.value}:number${el.style == null ? '' : ':' + style(el.style)}`);
    if (el.type === 3 || el.type === 4) out.add(`${el.value}:${el.type === 3 ? 'date' : 'time'}${el.style == null ? '' : ':' + style(el.style)}`);
    if (el.type === 5) out.add(`${el.value}:select:${Object.keys(el.options).sort().join('|')}`);
    if (el.type === 6) out.add(`${el.value}:${el.pluralType === 'ordinal' ? 'selectordinal' : 'plural'}`);
    if (el.type === 5 || el.type === 6) for (const o of Object.values(el.options)) argsOf(o.value, out);
    if (el.type === 8) argsOf(el.children, out);
  }
  return out;
};
const parsed = JSON.parse(readFileSync(new URL('icu.parse.json', dir), 'utf8')).map((message) => {
  try {
    return { message, ok: true, args: [...argsOf(parse(message, { ignoreTag: true, requiresOtherClause: true }))].sort() };
  } catch (e) {
    return { message, ok: false, error: e instanceof RangeError ? 'RangeError' : e.message };
  }
});
writeFileSync(new URL('icu.parse.expected.json', dir), JSON.stringify(parsed, null, 2) + '\n');
const icu = run(JSON.parse(readFileSync(new URL('icu.json', dir), 'utf8')));
writeFileSync(new URL('icu.expected.json', dir), JSON.stringify(icu, null, 2) + '\n');
console.log(`${parsed.length} ICU messages, ${icu.reduce((n, c) => n + c.calls.length, 0)} ICU calls`);
console.log(`${roundtrip.length} files, ${out.length} cases, ${out.reduce((n, c) => n + c.calls.length, 0)} calls, ${formats[0].calls.length} format calls`);
