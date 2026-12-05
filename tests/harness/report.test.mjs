import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdtemp, mkdir, writeFile, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { loadEnv, resolveConfig } from 'vite';
import { URL, fileURLToPath } from 'node:url';
import { rustReport, sanitize, vitestReport } from './report.mjs';

test('reads the final libtest result and preserves ignored cases', () => {
    const result = rustReport('test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.02s\n'
        + 'test result: FAILED. 2 passed; 1 failed; 8 ignored; 0 measured; 4 filtered out; finished in 1.30s\n');
    assert.deepEqual(result, { counts: { passed: 2, failed: 1, skipped: 8 }, durationMs: 1300, result: 'FAIL' });
});

test('rejects empty or incomplete or zero-case results', () => {
    assert.throws(() => rustReport('test result:'));
    assert.throws(() => rustReport('test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s'));
    assert.throws(() => vitestReport('{}'));
    assert.throws(() => vitestReport('{"numPassedTests":0,"numFailedTests":0,"numPendingTests":1,"numTodoTests":0}'));
});

test('does not expose local usernames, credentials or query values', () => {
    const raw = 'C:\\Users\\FixtureUser\\file\n/home/FixtureUser/item\nauthorization: Bearer private\nhttps://fixture.invalid/path?secret=private';
    const clean = sanitize(raw);
    assert.doesNotMatch(clean, /FixtureUser|private/);
    assert.match(clean, /redacted/);
});

test('fixture env directory cannot import the project dot-env canary', async () => {
    const root = await mkdtemp(join(tmpdir(), 'lk-env-canary-'));
    try {
        const fixture = join(root, 'empty');
        await mkdir(fixture);
        await writeFile(join(root, '.env.local'), 'VITE_LK_TEST_CANARY=forbidden\n');
        assert.equal(loadEnv('test', root).VITE_LK_TEST_CANARY, 'forbidden');
        assert.equal(loadEnv('test', fixture).VITE_LK_TEST_CANARY, undefined);
        const configFile = fileURLToPath(new URL('../../vitest.config.ts', import.meta.url));
        const config = await resolveConfig({ configFile, root, envDir: fixture }, 'serve', 'test');
        assert.equal(config.env.VITE_LK_TEST_CANARY, undefined);
        assert.match(config.define['import.meta.env.VITE_SUPABASE_URL'], /^"http:\/\/127\.0\.0\.1:/);
    } finally { await rm(root, { force: true, recursive: true }); }
});
