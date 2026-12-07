/**
 * Turn a Microsoft/Minecraft login failure into a translated message for the player.
 *
 * Errors arrive as plain strings from Tauri ("Authentication window was closed",
 * "Microsoft authentication error: access_denied", Xbox XSTS codes...). The setup wizard
 * used to swallow them and silently continue in offline mode, which then got the player
 * kicked from online-mode servers with no explanation.
 */
export type MicrosoftAuthErrorKey =
  | 'auth.authTimeout'
  | 'auth.authCanceled'
  | 'auth.authDenied'
  | 'auth.noMinecraftProfile'
  | 'auth.noXboxAccount'
  | 'auth.childAccount'
  | 'auth.authNetwork'
  | 'auth.authFailed';

export function classifyMicrosoftAuthError(error: unknown): MicrosoftAuthErrorKey {
  const message = (error instanceof Error ? error.message : String(error ?? '')).toLowerCase();

  if (message.includes('timeout') || message.includes('timed out')) return 'auth.authTimeout';
  if (message.includes('closed') || message.includes('cancel')) return 'auth.authCanceled';
  if (message.includes('access_denied') || message.includes('consent')) return 'auth.authDenied';
  // XSTS: account has no Xbox profile / is a child account without family consent
  if (message.includes('2148916233')) return 'auth.noXboxAccount';
  if (message.includes('2148916238') || message.includes('2148916235')) return 'auth.childAccount';
  // Owns no Minecraft, or Game Pass user who never created a Java profile
  if (
    message.includes('not_found') ||
    message.includes('profile not found') ||
    message.includes('does not own') ||
    message.includes('entitlement') ||
    message.includes('no minecraft')
  ) {
    return 'auth.noMinecraftProfile';
  }
  if (
    message.includes('microsoft_auth_unavailable') ||
    message.includes('error sending request') ||
    // reqwest's text when the connection goes silent while the body is being read (read timeout)
    message.includes('error decoding response body') ||
    message.includes('network') ||
    message.includes('dns') ||
    message.includes('connection')
  ) {
    return 'auth.authNetwork';
  }
  return 'auth.authFailed';
}
