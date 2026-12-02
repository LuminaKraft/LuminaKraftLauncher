import { describe, it, expect } from 'vitest';
import { classifyMicrosoftAuthError } from '../microsoftAuthError';

describe('classifyMicrosoftAuthError', () => {
  it('recognises the errors the Tauri login command returns', () => {
    expect(classifyMicrosoftAuthError('Authentication window was closed')).toBe('auth.authCanceled');
    expect(classifyMicrosoftAuthError('Authentication timeout')).toBe('auth.authTimeout');
    expect(classifyMicrosoftAuthError('Microsoft authentication error: access_denied')).toBe('auth.authDenied');
  });

  it('explains accounts that cannot play Minecraft Java', () => {
    expect(classifyMicrosoftAuthError('Failed to authenticate with Microsoft: XSTS error 2148916233')).toBe('auth.noXboxAccount');
    expect(classifyMicrosoftAuthError('XSTS 2148916238')).toBe('auth.childAccount');
    expect(classifyMicrosoftAuthError(new Error('Minecraft profile NOT_FOUND'))).toBe('auth.noMinecraftProfile');
  });

  it('separates network problems and falls back to a generic message', () => {
    expect(classifyMicrosoftAuthError('error sending request for url (https://login.live.com)')).toBe('auth.authNetwork');
    expect(classifyMicrosoftAuthError('error decoding response body')).toBe('auth.authNetwork');
    expect(classifyMicrosoftAuthError('something unexpected')).toBe('auth.authFailed');
    expect(classifyMicrosoftAuthError(undefined)).toBe('auth.authFailed');
  });
});
