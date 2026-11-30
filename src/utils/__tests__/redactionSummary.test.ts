import { describe, it, expect } from 'vitest';
import i18next from 'i18next';
import en from '../../locales/en/common.json';
import es from '../../locales/es/common.json';
import { formatHiddenList } from '../redactionSummary';

async function translator(lng: 'en' | 'es') {
  const i18n = i18next.createInstance();
  await i18n.init({
    lng,
    resources: { en: { common: en }, es: { common: es } },
    ns: ['common'],
    defaultNS: 'common',
    interpolation: { escapeValue: false },
  });
  return (key: string, options?: Record<string, unknown>) => i18n.t(key, options) as string;
}

describe('formatHiddenList', () => {
  it('returns null when nothing was hidden', async () => {
    const t = await translator('en');
    expect(formatHiddenList({ tokens: 0, ips: 0, emails: 0, paths: 0 }, t, 'en')).toBeNull();
    expect(formatHiddenList(null, t, 'en')).toBeNull();
  });

  it('uses singular and plural forms in English', async () => {
    const t = await translator('en');
    expect(formatHiddenList({ tokens: 1, ips: 2, emails: 0, paths: 0 }, t, 'en')).toBe('1 token and 2 IP addresses');
    expect(formatHiddenList({ tokens: 2, ips: 0, emails: 1, paths: 3 }, t, 'en')).toBe('2 tokens, 1 email, and 3 user paths');
  });

  it('uses singular and plural forms in Spanish', async () => {
    const t = await translator('es');
    expect(formatHiddenList({ tokens: 1, ips: 0, emails: 0, paths: 14 }, t, 'es')).toBe('1 token y 14 rutas de usuario');
    expect(formatHiddenList({ tokens: 0, ips: 1, emails: 2, paths: 0 }, t, 'es')).toBe('1 IP y 2 correos');
  });

  it('never shows a raw translation key', async () => {
    for (const lng of ['en', 'es'] as const) {
      const t = await translator(lng);
      const text = formatHiddenList({ tokens: 3, ips: 3, emails: 3, paths: 3 }, t, lng);
      expect(text).not.toContain('shareLog.count');
    }
  });
});
