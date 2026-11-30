import { invoke } from '@tauri-apps/api/core';
import type { TFunction } from 'i18next';

interface Presence {
  details: string;
  state?: string;
  startedAt?: number;
  imageUrl?: string;
  imageText?: string;
  buttonLabel?: string;
}

// Fire-and-forget: Rich Presence must never surface errors to the player
function send(command: string, args?: Record<string, unknown>) {
  invoke(command, args).catch((err) => console.debug('[discord presence]', err));
}

export function showMenuPresence(t: TFunction) {
  const presence: Presence = {
    details: t('richPresence.inMenu'),
    buttonLabel: t('richPresence.getLauncher'),
  };
  send('discord_presence_set', { presence });
}

export function showPlayingPresence(t: TFunction, modpackName: string, logoUrl?: string) {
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
