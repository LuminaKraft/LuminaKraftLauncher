import { describe, it, expect } from 'vitest';
import i18n from '../index';

describe('<html lang> follows the chosen language (L-09)', () => {
  it('updates when the language changes', async () => {
    await i18n.changeLanguage('en');
    expect(document.documentElement.lang).toBe('en');
    await i18n.changeLanguage('es');
    expect(document.documentElement.lang).toBe('es');
  });
});
