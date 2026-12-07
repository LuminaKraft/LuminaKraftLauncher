import { useEffect, useRef, useState } from 'react';
import AuthService from '../services/authService';
import type { MicrosoftAccount, UserSettings } from '../types/launcher';
import { isRevokedSessionError, isUsableAccount } from '../utils/microsoftSession';

/** Refresh this long before the token expires */
const MARGIN_MS = 120_000;
/** Waits after each attempt that did not give a healthy token; then it stops trying */
export const RETRY_DELAYS_MS = [60_000, 300_000, 900_000];
/** setTimeout fires at once with anything bigger (a clock far behind would loop) */
const MAX_TIMER_MS = 2_000_000_000;

/**
 * Keep the Microsoft token fresh. An answer is applied only if the session that asked for it is
 * still the current one, and attempts are limited, so a wrong system clock or an unreachable
 * provider cannot turn into a loop. It never signs the player out.
 */
export function useMicrosoftTokenRefresh(
  settings: UserSettings,
  current: () => UserSettings,
  apply: (_account: MicrosoftAccount) => void,
  onRevoked: () => void,
): void {
  const [round, setRound] = useState(0);
  const state = useRef({ uuid: '', inFlight: '', revoked: '', lastAt: 0, failures: 0 });
  const { authMethod, microsoftAccount: account } = settings;

  useEffect(() => {
    const s = state.current;
    if (authMethod !== 'microsoft' || !account) return;
    if (s.uuid !== account.uuid) Object.assign(s, { uuid: account.uuid, failures: 0, lastAt: 0 });
    const token = account.refreshToken;
    // '' until the tokens come back from the OS credential store
    if (!token || token === s.revoked || s.failures > RETRY_DELAYS_MS.length) return;

    const run = async () => {
      if (current().microsoftAccount?.refreshToken !== token || s.inFlight === token) return;
      s.inFlight = token;
      s.lastAt = Date.now();
      const stillCurrent = () =>
        current().authMethod === 'microsoft' && current().microsoftAccount?.refreshToken === token;
      try {
        const refreshed = await AuthService.getInstance().refreshMicrosoftToken(token);
        if (!stillCurrent()) return;
        if (!isUsableAccount(refreshed)) {
          s.failures += 1;
          console.warn('Microsoft refresh returned an incomplete account, keeping the current one');
          return;
        }
        const healthy = refreshed.exp * 1000 - Date.now() > MARGIN_MS;
        s.failures = healthy ? 0 : s.failures + 1;
        apply(refreshed);
      } catch (error) {
        if (!stillCurrent()) return;
        console.error('Automatic Microsoft token refresh failed:', error);
        if (isRevokedSessionError(error)) {
          s.revoked = token;
          onRevoked();
        } else {
          s.failures += 1;
        }
      } finally {
        if (s.inFlight === token) s.inFlight = '';
        setRound(value => value + 1);
      }
    };

    const due = account.exp * 1000 - MARGIN_MS - Date.now();
    const backoff = s.failures ? s.lastAt + RETRY_DELAYS_MS[s.failures - 1] - Date.now() : 0;
    const timer = setTimeout(() => void run(), Math.min(Math.max(due, backoff, 0), MAX_TIMER_MS));
    return () => clearTimeout(timer);
  }, [authMethod, account?.uuid, account?.exp, account?.refreshToken, round]);

  // The connection or the player is back: failed attempts may start over
  useEffect(() => {
    const retry = () => {
      const s = state.current;
      if (!s.failures || Date.now() - s.lastAt < RETRY_DELAYS_MS[0]) return;
      s.failures = 0;
      setRound(value => value + 1);
    };
    window.addEventListener('online', retry);
    window.addEventListener('focus', retry);
    return () => {
      window.removeEventListener('online', retry);
      window.removeEventListener('focus', retry);
    };
  }, []);
}
