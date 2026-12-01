import { describe, it, expect, vi, beforeEach } from 'vitest';

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn((_cmd: string, _args?: { presence: Record<string, unknown> }) => Promise.resolve()),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

import i18n from '../../i18n';
import { showMenuPresence, showPlayingPresence, playingNameFor } from '../discordPresence';

const sentPresence = () => {
  const calls = invokeMock.mock.calls;
  return calls[calls.length - 1][1]!.presence;
};

describe('discordPresence', () => {
  beforeEach(async () => {
    invokeMock.mockClear();
    await i18n.changeLanguage('en');
  });

  it('shows the menu texts in Spanish even when the launcher is in English', () => {
    showMenuPresence();
    expect(invokeMock).toHaveBeenCalledWith('discord_presence_set', expect.anything());
    expect(sentPresence().details).toBe('En el menú');
    expect(sentPresence().buttonLabel).toBe('Descargar launcher');
  });

  it('shows the playing text in Spanish with the modpack name', () => {
    showPlayingPresence('Fabulously Optimized');
    expect(sentPresence().details).toBe('Jugando a Fabulously Optimized');
    expect(sentPresence().imageText).toBe('Fabulously Optimized');
  });
});

describe('playingNameFor', () => {
  it('prefers the catalog name and does not read the instance', async () => {
    const load = vi.fn(async () => 'Instance name');
    expect(await playingNameFor('pack_id', 'Catalog name', load)).toBe('Catalog name');
    expect(load).not.toHaveBeenCalled();
  });

  it('uses the instance name for an imported modpack', async () => {
    expect(await playingNameFor('Fabulously_Optimized', undefined, async () => 'Fabulously Optimized'))
      .toBe('Fabulously Optimized');
  });

  it('falls back to the id when the instance has no name or cannot be read', async () => {
    expect(await playingNameFor('pack_id', undefined, async () => undefined)).toBe('pack_id');
    expect(await playingNameFor('pack_id', undefined, async () => { throw new Error('no metadata'); })).toBe('pack_id');
  });
});
