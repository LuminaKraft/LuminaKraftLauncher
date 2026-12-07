import { describe, it, expect } from 'vitest';
import { matchKnownError, matchImportError, mergeKnownErrors, isValidKnownError, type KnownError } from '../knownErrors';

describe('matchKnownError', () => {
  it('returns null for empty input', () => {
    expect(matchKnownError('')).toBeNull();
  });

  it('matches the game crash marker only exactly, not real error text', () => {
    expect(matchKnownError('game_crashed')?.id).toBe('game_crashed');
    expect(matchKnownError('the game_crashed while loading')?.id).not.toBe('game_crashed');
  });

  it('matches the outdated modpack error from the pre-launch check', () => {
    const e = matchKnownError('MODPACK_OUTDATED: Modpack version does not match the server');
    expect(e?.id).toBe('modpack_outdated');
    expect(e?.canRetry).toBe(false);
  });

  it('asks to repair after an update that did not finish', () => {
    const e = matchKnownError('Error: UPDATE_INCOMPLETE: the last update of this modpack did not finish');
    expect(e?.id).toBe('update_incomplete');
    expect(e?.es.solution).toContain('Reinstalar modpack');
  });

  it('matches CurseForge API batch failures', () => {
    const e = matchKnownError('Failed to connect to CurseForge API after 3 attempts: timeout');
    expect(e?.id).toBe('curseforge_api');
    expect(e?.canRetry).toBe(true);
  });

  it('matches the expired Microsoft session error from launch', () => {
    const e = matchKnownError('MICROSOFT_SESSION_EXPIRED: could not refresh Microsoft session: 400');
    expect(e?.id).toBe('microsoft_session_expired');
    expect(e?.canRetry).toBe(false);
  });

  it('tells a Microsoft outage apart from an expired session', () => {
    const e = matchKnownError('MICROSOFT_AUTH_UNAVAILABLE: Microsoft sign-in unavailable: Xbox returned HTTP 503');
    expect(e?.id).toBe('microsoft_auth_unavailable');
    expect(e?.canRetry).toBe(true);
  });

  it('matches eocd / corrupted zip patterns case-insensitively', () => {
    const e = matchKnownError('Error: Could not find EOCD signature');
    expect(e?.id).toBe('eocd');
    expect(e?.canRetry).toBe(true);
    expect(e?.isAutoRetryable).toBe(true);
  });

  it('matches os_error_32 pattern', () => {
    const e = matchKnownError('failed: os error 32');
    expect(e?.id).toBe('os_error_32');
    expect(e?.isAutoRetryable).toBe(false);
  });

  it('matches decoding_response pattern', () => {
    const e = matchKnownError('Error decoding response from server');
    expect(e?.id).toBe('decoding_response');
  });

  it('matches mojang_connection pattern via regex', () => {
    const e = matchKnownError('failed to connect to piston-meta.mojang.com');
    expect(e?.id).toBe('mojang_connection');
  });

  it('returns null for unknown errors', () => {
    expect(matchKnownError('completely unrelated bug 42')).toBeNull();
  });

  it('has a specific explanation for every crash cause the backend reports', () => {
    for (const cause of ['out_of_memory', 'wrong_java', 'duplicate_mods', 'missing_dependency', 'mod_conflict', 'graphics_driver', 'corrupt_file']) {
      expect(matchKnownError(`crash_cause:${cause}`)?.id).toBe(`crash_${cause}`);
    }
    // The generic crash entry is still matched only by its exact marker
    expect(matchKnownError('crash_cause:out_of_memory')?.id).not.toBe('game_crashed');
  });
});

describe('matchImportError', () => {
  it('recognises a damaged ZIP picked by the player, without retry', () => {
    const e = matchImportError('End of data reached (data length = 0, required = 4). Corrupted zip ?');
    expect(e?.id).toBe('import_zip_corrupt');
    expect(e?.canRetry).toBe(false);
  });

  it('recognises every JSZip message seen for broken or non-ZIP files', () => {
    for (const message of [
      "Corrupted zip: can't find end of central directory",
      'End of data reached (data length = 0, asked index = 4). Corrupted zip ?',
      "Can't find end of central directory : is this a zip file ? If it is, see https://stuk.github.io/jszip/documentation/howto/read_zip.html",
      'Corrupted zip: missing 55960 bytes.',
    ]) {
      expect(matchImportError(message)?.id).toBe('import_zip_corrupt');
    }
  });

  it('falls back to the general list for other errors', () => {
    expect(matchImportError('game_crashed')?.id).toBe('game_crashed');
    expect(matchImportError('')).toBeNull();
  });

  it('is never returned for install errors', () => {
    expect(matchKnownError('End of data reached. Corrupted zip ?')?.id).not.toBe('import_zip_corrupt');
  });
});

describe('mergeKnownErrors (remote known-errors.json)', () => {
  const entry = (id: string, patterns: string[]): KnownError => ({
    id, patterns, canRetry: false, isAutoRetryable: false,
    en: { title: 'T', solution: 'S' }, es: { title: 'T', solution: 'S' },
  });

  it('drops remote entries without the full shape instead of breaking the matcher', () => {
    const merged = mergeKnownErrors(
      [{ id: 'broken' }, { ...entry('no_es', ['x']), es: undefined }, entry('good', ['good pattern'])],
      [entry('local', ['local pattern'])],
    );
    expect(merged.map(e => e.id)).toEqual(['good', 'local']);
  });

  it('falls back to the local list when errors is not an array', () => {
    expect(mergeKnownErrors(null, [entry('local', ['x'])]).map(e => e.id)).toEqual(['local']);
  });

  it('keeps local crash_ and preflight_ entries first and never replaced', () => {
    const merged = mergeKnownErrors(
      [entry('anything', ['.*']), entry('crash_out_of_memory', ['remote'])],
      [entry('crash_out_of_memory', ['local']), entry('eocd', ['eocd'])],
    );
    expect(merged[0]).toMatchObject({ id: 'crash_out_of_memory', patterns: ['local'] });
    expect(merged.map(e => e.id)).toEqual(['crash_out_of_memory', 'anything', 'eocd']);
  });

  it('accepts a full entry', () => {
    expect(isValidKnownError(entry('ok', ['p']))).toBe(true);
    expect(isValidKnownError({ ...entry('ok', ['p']), patterns: [] })).toBe(false);
  });
});

describe('known-errors.json in the repo', () => {
  it('only has entries every launcher accepts', async () => {
    const data = (await import('../../../known-errors.json')).default as { errors: unknown[] };
    const invalid = data.errors.filter(e => !isValidKnownError(e)).map(e => (e as { id?: string }).id);
    expect(invalid).toEqual([]);
  });
});

describe('disk write errors', () => {
  it('are explained as a disk problem, not a network one', () => {
    const e = matchKnownError('DISK_WRITE_ERROR: could not save C:/x/mods/a.jar: There is not enough space on the disk. (os error 112)');
    expect(e?.id).toBe('preflight_disk_write');
  });
});
