import { describe, it, expect } from 'vitest';
import { suggestTier, tierErrorKey } from '../tiers';

describe('suggestTier', () => {
  const all = ['low', 'medium', 'high'] as const;

  it('maps RAM to a tier, 6144 MB counting as medium', () => {
    expect(suggestTier(4096, all)).toBe('low');
    expect(suggestTier(6143, all)).toBe('low');
    expect(suggestTier(6144, all)).toBe('medium');
    expect(suggestTier(12288, all)).toBe('medium');
    expect(suggestTier(16384, all)).toBe('high');
  });

  it('falls back to the nearest tier the modpack has', () => {
    expect(suggestTier(32768, ['low', 'medium'])).toBe('medium');
    expect(suggestTier(2048, ['medium', 'high'])).toBe('medium');
    expect(suggestTier(8192, ['low', 'high'])).toBe('low');
  });

  it('returns null with no tiers', () => {
    expect(suggestTier(8192, [])).toBeNull();
  });
});

describe('tierErrorKey', () => {
  it('maps backend codes to i18n keys', () => {
    expect(tierErrorKey('TIER_BUSY')).toBe('tiers.errors.busy');
    expect(tierErrorKey(new Error('TIER_UNAVAILABLE'))).toBe('tiers.errors.unavailable');
    expect(tierErrorKey('boom')).toBe('tiers.errors.generic');
  });
});
