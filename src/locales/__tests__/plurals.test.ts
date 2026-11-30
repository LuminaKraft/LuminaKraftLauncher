import { describe, it, expect } from 'vitest';
import i18next from 'i18next';
import en from '../en/common.json';
import es from '../es/common.json';

async function makeT(lng: 'en' | 'es') {
  const instance = i18next.createInstance();
  await instance.init({
    lng,
    ns: ['common'],
    defaultNS: 'common',
    resources: { en: { common: en }, es: { common: es } },
    interpolation: { escapeValue: false },
  });
  return instance.t;
}

describe('plural keys (i18next v4 JSON format: _one / _other)', () => {
  it('picks singular and plural for modpacks.availableCount in English', async () => {
    const t = await makeT('en');
    expect(t('modpacks.availableCount', { count: 1 })).toBe('1 modpack available');
    expect(t('modpacks.availableCount', { count: 3 })).toBe('3 modpacks available');
    expect(t('modpacks.availableCount', { count: 0 })).toBe('0 modpacks available');
  });

  it('picks singular and plural for modpacks.availableCount in Spanish', async () => {
    const t = await makeT('es');
    expect(t('modpacks.availableCount', { count: 1 })).toBe('1 modpack disponible');
    expect(t('modpacks.availableCount', { count: 3 })).toBe('3 modpacks disponibles');
  });

  it('has no plural key left only in the old _plural format', () => {
    const check = (obj: Record<string, unknown>, path: string[] = []): string[] =>
      Object.entries(obj).flatMap(([key, value]) => {
        if (value && typeof value === 'object') return check(value as Record<string, unknown>, [...path, key]);
        if (!key.endsWith('_plural')) return [];
        const base = key.slice(0, -'_plural'.length);
        return `${base}_other` in obj ? [] : [[...path, key].join('.')];
      });
    expect(check(en)).toEqual([]);
    expect(check(es)).toEqual([]);
  });
});
