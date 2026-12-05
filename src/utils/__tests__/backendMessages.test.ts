import { describe, it, expect } from 'vitest';
import { translateInstallPolicyError, translateIntegrityIssue, translateRejectedManualMods } from '../backendMessages';

// Fake t(): returns "key|path|file" so the tests can see what was picked
const t = (key: string, options?: Record<string, unknown>) =>
  [key, options?.path ?? '', options?.file ?? ''].join('|');

describe('translateIntegrityIssue', () => {
  it('translates every message format_issues() produces in Rust', () => {
    expect(translateIntegrityIssue('Modified file: mods/foo.jar (expected: abc..., actual: xyz...)', t))
      .toBe('integrity.issue.modified|mods/foo.jar|');
    expect(translateIntegrityIssue('Unauthorized file: mods/bar.jar', t)).toBe('integrity.issue.unauthorized|mods/bar.jar|');
    expect(translateIntegrityIssue('Missing file: kubejs/server_scripts/x.js', t)).toBe('integrity.issue.missing|kubejs/server_scripts/x.js|');
    expect(translateIntegrityIssue('Invalid integrity signature (possible tampering)', t)).toBe('integrity.issue.invalidSignature||');
    expect(translateIntegrityIssue('Missing integrity data: repair the modpack', t)).toBe('integrity.issue.missingData||');
    expect(translateIntegrityIssue('Could not read some modpack files (an antivirus may be scanning them): os error 32', t))
      .toBe('integrity.issue.readError||');
    expect(translateIntegrityIssue('Modpack version does not match the server (installed: a..., server: b...)', t))
      .toBe('integrity.issue.outdated||');
  });

  it('keeps unknown text unchanged', () => {
    expect(translateIntegrityIssue('Something else', t)).toBe('Something else');
  });
});

describe('translateRejectedManualMods', () => {
  it('translates each rejected file with its reason', () => {
    const err = 'MANUAL_MODS_REJECTED: a.jar::hash_mismatch; b.jar::not_pending';
    expect(translateRejectedManualMods(err, t)).toBe(
      'failedMods.rejectReason.hash_mismatch||a.jar\nfailedMods.rejectReason.not_pending||b.jar'
    );
  });

  it('handles errors wrapped in an Error object and unknown reasons', () => {
    expect(translateRejectedManualMods(new Error('MANUAL_MODS_REJECTED: c.jar::weird'), t)).toBe('c.jar::weird');
  });

  it('returns null for other errors', () => {
    expect(translateRejectedManualMods('Could not copy a.jar: os error 5', t)).toBeNull();
  });
});

describe('translateInstallPolicyError', () => {
  it('distinguishes a CDN denial from a 401 from the proxy', () => {
    expect(translateInstallPolicyError(new Error('Failed to install modpack: CF_CDN_UNAUTHORIZED'), t))
      .toBe('errors.reason.curseforgeCdnDenied||');
    expect(translateInstallPolicyError('Proxy HTTP 401 Unauthorized', t)).toBeNull();
  });

  it('preserves the case of conflict paths and interpolates both', () => {
    expect(translateInstallPolicyError(
      'Failed to install: INSTALL_FILE_CONFLICT: ["mods/Extra.JAR","resourcepacks/foo.zip"]',
      (key, options) => [key, options?.paths].join('|'),
    )).toBe('errors.reason.installFileConflict|mods/Extra.JAR, resourcepacks/foo.zip');
  });
});
