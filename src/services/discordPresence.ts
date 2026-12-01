import { invoke } from '@tauri-apps/api/core';
import i18next from 'i18next';

interface Presence {
  details: string;
  state?: string;
  startedAt?: number;
  imageUrl?: string;
  imageText?: string;
  buttonLabel?: string;
}

// Discord does not tell Rich Presence clients the user's language, so the
// texts are always in Spanish, whatever language the launcher is in
const tEs = () => i18next.getFixedT('es', 'common');

// Fire-and-forget: Rich Presence must never surface errors to the player
function send(command: string, args?: Record<string, unknown>) {
  invoke(command, args).catch((err) => console.debug('[discord presence]', err));
}

/**
 * Name to show while playing: the catalog's name, else the instance's own name
 * (an imported modpack is not in the catalog), else the instance id.
 */
export async function playingNameFor(
  modpackId: string,
  catalogName: string | undefined,
  loadInstanceName: () => Promise<string | undefined>,
): Promise<string> {
  if (catalogName) return catalogName;
  try {
    return (await loadInstanceName()) || modpackId;
  } catch {
    return modpackId;
  }
}

export function showMenuPresence() {
  const t = tEs();
  const presence: Presence = {
    details: t('richPresence.inMenu'),
    buttonLabel: t('richPresence.getLauncher'),
  };
  send('discord_presence_set', { presence });
}

export function showPlayingPresence(modpackName: string, logoUrl?: string) {
  const t = tEs();
  const presence: Presence = {
    details: t('richPresence.playing', { name: modpackName }),
    startedAt: Date.now(),
    imageUrl: logoUrl,
    imageText: modpackName,
    buttonLabel: t('richPresence.getLauncher'),
  };
  send('discord_presence_set', { presence });
}

export function clearPresence() {
  send('discord_presence_clear');
}
