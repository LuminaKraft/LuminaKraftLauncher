import type { MicrosoftAccount } from '../types/launcher';

/** A sign-in result that can really be used: anything less must not replace a stored session */
export function isUsableAccount(account: MicrosoftAccount | null | undefined): account is MicrosoftAccount {
  return Boolean(account?.accessToken && account.refreshToken && account.uuid && account.username);
}

/** The provider refused the session (revoked or rejected), as opposed to being unreachable */
export function isRevokedSessionError(error: unknown): boolean {
  return String(error).includes('MICROSOFT_SESSION_EXPIRED');
}
