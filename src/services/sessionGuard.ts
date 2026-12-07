/**
 * Keeps a LuminaKraft session that was closed on this device from coming back: a token refresh
 * or sign-in that was already running would otherwise write it again.
 */
export const SESSION_STORAGE_KEY = 'luminakraft-auth';

let closed = false;

export const closeSessionStorage = (): void => { closed = true; };
/** Call right before storing a session the player has just asked for */
export const openSessionStorage = (): void => { closed = false; };

export const sessionStorageAdapter = {
  getItem: (key: string): string | null => localStorage.getItem(key),
  setItem: (key: string, value: string): void => {
    if (closed && key === SESSION_STORAGE_KEY) return;
    localStorage.setItem(key, value);
  },
  removeItem: (key: string): void => localStorage.removeItem(key),
};
