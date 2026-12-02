import { describe, expect, it } from 'vitest';
import type { Modpack } from '../../types/launcher';
import { overlayCatalog } from '../catalogOverlay';

const local = { id: 'a', name: 'Old', logo: 'https://cdn/old.jpg', backgroundImage: 'meta/b.jpg' } as Modpack;

describe('overlayCatalog', () => {
  it('prefers what the catalog says now and keeps what it lacks', () => {
    const shown = overlayCatalog(local, { id: 'a', name: 'New', logo: 'https://cdn/new.jpg' } as Modpack);
    expect(shown.name).toBe('New');
    expect(shown.logo).toBe('https://cdn/new.jpg');
    expect(shown.backgroundImage).toBe('meta/b.jpg');
  });

  it('leaves a modpack that is not in the catalog alone', () => {
    expect(overlayCatalog(local, undefined)).toBe(local);
  });
});
