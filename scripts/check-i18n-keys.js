#!/usr/bin/env node
// Fails when code calls t('some.key') with a key missing from es or en.
// See docs/design/diseno-visual.md §8.2. Only static keys are checked:
// t(`dynamic.${x}`) and t(variable) are skipped.

import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = path.join(root, 'src');
const locales = ['es', 'en'];

function flatten(obj, prefix = '', out = new Set()) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === 'object') flatten(v, key, out);
    else out.add(key);
  }
  return out;
}

function listSources(dir, out = []) {
  for (const name of fs.readdirSync(dir)) {
    const full = path.join(dir, name);
    if (fs.statSync(full).isDirectory()) {
      if (name !== '__tests__' && name !== 'test') listSources(full, out);
    } else if (/\.(ts|tsx)$/.test(name) && !/\.test\./.test(name)) {
      out.push(full);
    }
  }
  return out;
}

const dictionaries = Object.fromEntries(
  locales.map((lng) => [
    lng,
    flatten(JSON.parse(fs.readFileSync(path.join(srcDir, 'locales', lng, 'common.json'), 'utf8'))),
  ]),
);

// A key also counts as present when only its plural forms exist (key_one, key_other).
const has = (dict, key) => dict.has(key) || [...dict].some((k) => k.startsWith(`${key}_`));

const missing = [];
const callPattern = /\bt\(\s*(['"])([A-Za-z0-9_.-]+)\1/g;

for (const file of listSources(srcDir)) {
  const lines = fs.readFileSync(file, 'utf8').split('\n');
  lines.forEach((line, i) => {
    for (const match of line.matchAll(callPattern)) {
      const key = match[2];
      const absent = locales.filter((lng) => !has(dictionaries[lng], key));
      if (absent.length) {
        missing.push(`${path.relative(root, file).replace(/\\/g, '/')}:${i + 1}  ${key}  (falta en: ${absent.join(', ')})`);
      }
    }
  });
}

if (missing.length) {
  console.error(`✖ ${missing.length} clave(s) de traducción no existen:\n  ${missing.join('\n  ')}`);
  console.error('Añádelas en src/locales/es/common.json y src/locales/en/common.json.');
  process.exit(1);
}
console.log('✔ Todas las claves de traducción usadas existen en es y en.');
