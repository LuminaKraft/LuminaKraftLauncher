/**
 * Translate the fixed English messages the Rust backend returns into i18n keys,
 * so players see them in their own language. The backend text stays in English
 * (it is also what ends up in logs and support reports).
 */

type Translate = (_key: string, _options?: Record<string, unknown>) => string;

export function translateInstallPolicyError(error: unknown, t: Translate): string | null {
  const message = error instanceof Error ? error.message : String(error);
  if (/\bCF_CDN_UNAUTHORIZED\b/.test(message)) return t('errors.reason.curseforgeCdnDenied');

  const recovery = message.match(/\bINSTANCE_RECOVERY_REQUIRED:\s*("(?:[^"\\]|\\.)*")/);
  if (recovery) {
    try {
      return t('errors.reason.instanceRecoveryRequired', { path: JSON.parse(recovery[1]) });
    } catch {
      return null;
    }
  }

  // Rust reports these two with the file or id that caused them
  const unresolved = message.match(/\bINSTANCE_OPTIONAL_FILE_UNRESOLVED: [^\n]*?so ([^\n]+?) cannot be retired safely/);
  if (unresolved) return t('errors.reason.optionalFileUnresolved', { path: unresolved[1] });
  const missing = message.match(/\bINSTANCE_REQUIRED_FILE_MISSING: ([^\n]+)/);
  if (missing) {
    // CurseForge reports a whole JSON record: the player only needs the file name
    const name = missing[1].match(/"fileName":("(?:[^"\\]|\\.)*")/);
    return t('errors.reason.requiredFileMissing', { path: name ? JSON.parse(name[1]) : missing[1].trim() });
  }

  const conflict = message.match(/\bINSTALL_FILE_CONFLICT: (\[[^\n]*\])(?: reason=(inventory|repair))?/);
  if (!conflict) return null;
  const key = conflict[2] === 'inventory' ? 'errors.reason.inventoryUntrusted'
    : conflict[2] === 'repair' ? 'errors.reason.repairIncomplete'
    : 'errors.reason.installFileConflict';
  try {
    const paths: unknown = JSON.parse(conflict[1]);
    if (Array.isArray(paths) && paths.every(path => typeof path === 'string')) {
      return t(key, { paths: paths.join(', ') });
    }
  } catch {
    // Match the error even if an older backend returned paths in a different format.
  }
  return t(key, { paths: conflict[1] });
}

const INTEGRITY_PATTERNS: Array<[RegExp, string]> = [
  [/^Modified file: (.+?) \(expected:/, 'integrity.issue.modified'],
  [/^Unauthorized file: (.+)$/, 'integrity.issue.unauthorized'],
  [/^Missing file: (.+)$/, 'integrity.issue.missing'],
  [/^Invalid integrity signature/, 'integrity.issue.invalidSignature'],
  [/^Missing integrity data/, 'integrity.issue.missingData'],
  [/^Could not read some modpack files/, 'integrity.issue.readError'],
  [/^Modpack version does not match the server/, 'integrity.issue.outdated'],
];

/** Integrity issue from `verify_instance_integrity` → translated line (unknown text is kept as is). */
export function translateIntegrityIssue(issue: string, t: Translate): string {
  for (const [pattern, key] of INTEGRITY_PATTERNS) {
    const match = issue.match(pattern);
    if (match) {
      return t(key, { path: match[1] });
    }
  }
  return issue;
}

const MANUAL_MODS_PREFIX = 'MANUAL_MODS_REJECTED:';
const REJECT_REASONS = new Set(['not_pending', 'no_data', 'bad_name', 'hash_mismatch']);

/**
 * Error from `add_verified_mods_to_instance` → one translated line per rejected file.
 * Format sent by Rust: "MANUAL_MODS_REJECTED: file.jar::reason; other.jar::reason".
 * Returns null when the error is not a rejection list (show it as a normal error).
 */
export function translateRejectedManualMods(error: unknown, t: Translate): string | null {
  const message = error instanceof Error ? error.message : String(error);
  const start = message.indexOf(MANUAL_MODS_PREFIX);
  if (start === -1) return null;

  return message
    .slice(start + MANUAL_MODS_PREFIX.length)
    .split(';')
    .map(entry => entry.trim())
    .filter(Boolean)
    .map(entry => {
      const separator = entry.lastIndexOf('::');
      const file = separator === -1 ? entry : entry.slice(0, separator);
      const reason = separator === -1 ? '' : entry.slice(separator + 2);
      return REJECT_REASONS.has(reason)
        ? t(`failedMods.rejectReason.${reason}`, { file })
        : entry;
    })
    .join('\n');
}
