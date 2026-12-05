/* global process */
import { createHash } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { environment, run, stopAll } from '../tests/harness/process.mjs';
import { markdown, rustReport, sanitize, vitestReport } from '../tests/harness/report.mjs';
import { packagingCheck } from '../tests/harness/native-build.mjs';

const cwd = dirname(dirname(fileURLToPath(import.meta.url)));
const [mode, ...args] = process.argv.slice(2);
const filter = args.includes('--case') ? args[args.indexOf('--case') + 1] : undefined;
const quick = ['harness-report', 'frontend', 'packaging-rejects-harness'];
const integration = ['harness_disk_gate', 'harness_repair', 'harness_imports', 'harness_network_and_scope',
    'harness_modified_managed_file', 'harness_safe_update_constraints', 'rust'];
const usage = 'Usage: node scripts/test-harness.mjs quick|integration|all|e2e [--case <exact-name>] [--platform windows] [--with-e2e]';
if (!['quick', 'integration', 'all', 'e2e'].includes(mode)) throw new Error(usage);
const native = mode === 'e2e' || mode === 'all' && args.includes('--with-e2e');
const names = [...(mode === 'quick' || mode === 'all' ? quick : []),
    ...(mode === 'integration' || mode === 'all' ? integration : []), ...(native ? ['native-e2e'] : [])];
const expected = new Set([...(filter ? ['--case', filter] : []),
    ...(args.includes('--with-e2e') && mode === 'all' ? ['--with-e2e'] : []),
    ...(native && args.includes('--platform') ? ['--platform', 'windows'] : [])]);
if (args.length !== expected.size || args.some(arg => !expected.has(arg)) || filter && !names.includes(filter)) throw new Error(usage);

const folder = await mkdtemp(join(tmpdir(), 'lumina-tests-'));
const envFolder = await mkdtemp(join(folder, 'env-'));
const report = {
    schemaVersion: 1, revision: null, dirty: null, workspaceFingerprint: null, platform: `${process.platform}-${process.arch}`,
    toolchain: { node: process.version, cargo: null },
    suites: [], counts: { passed: 0, failed: 0, skipped: 0, unverified: 0 }, benchmark: null,
    limitations: ['UNVERIFIED — native Linux, native macOS, OneDrive, Unicode/NTFS equivalence and installer updater restart.',
        'Live CurseForge, Modrinth, Supabase/R2 and cold Minecraft/Java installs were excluded from the fixtures.'],
    result: 'FAIL',
};
let interrupted = false;
function interrupt() {
    interrupted = true;
    void stopAll();
}
process.on('SIGINT', interrupt);
process.on('SIGTERM', interrupt);

function childEnv() {
    return environment({ LK_HARNESS_ENV_DIR: envFolder });
}

async function measured(name) {
    const time = Date.now();
    const evidence = `${name}.log`;
    const commands = { cwd, env: childEnv(), evidence: join(folder, evidence) };
    const result = await run(process.execPath, ['--test', '--test-reporter=tap', 'tests/harness/report.test.mjs'], commands);
    if (result.code !== 0 || result.interrupted) throw new Error('Harness report unit tests failed');
    const passed = Number(/^# pass (\d+)\r?$/m.exec(result.stdout)?.[1]);
    if (!passed) throw new Error('Harness unit runner executed zero cases');
    return { result: 'PASS', evidence, durationMs: Date.now() - time, counts: { passed, failed: 0, skipped: 0 } };
}

async function frontend() {
    const evidence = 'frontend.log';
    const raw = join(folder, 'vitest-private-output.json');
    try {
        const result = await run(process.execPath, [
            'node_modules/vitest/vitest.mjs', 'run', '--config', 'vitest.config.ts', '--reporter=json', '--outputFile', raw,
        ], { cwd, env: childEnv(), evidence: join(folder, evidence) });
        if (result.interrupted || result.signal) throw new Error('Vitest interrupted');
        const stats = vitestReport(await readFile(raw, 'utf8'));
        return { ...stats, evidence, durationMs: result.durationMs, result: result.code === 0 ? stats.result : 'FAIL' };
    } finally { await rm(raw, { force: true }); }
}

async function rust(name) {
    const evidence = `${name}.log`;
    const options = ['test', '--locked', '--offline', ...(name === 'rust' ? [] : ['test_harness::tests::' + name, '--', '--exact'])];
    const result = await run('cargo', options, { cwd: join(cwd, 'src-tauri'), env: childEnv(), evidence: join(folder, evidence) });
    if (result.interrupted || result.signal) throw new Error('Rust suite interrupted');
    const stats = rustReport(result.stdout + '\n' + result.stderr);
    return { ...stats, evidence, result: result.code === 0 ? stats.result : 'FAIL' };
}

async function record(name) {
    const kind = name === 'native-e2e' ? 'mixed' : name === 'packaging-rejects-harness' ? 'native' : 'local-fixture';
    const resultsFolder = join(folder, name);
    let suite;
    try {
        if (name === 'harness-report') suite = await measured(name);
        else if (name === 'frontend') suite = await frontend();
        else if (name === 'packaging-rejects-harness' || name === 'native-e2e') {
            await mkdir(resultsFolder);
            suite = name === 'native-e2e'
                ? await (await import('../tests/harness/native-e2e.mjs')).nativeE2E(cwd, resultsFolder)
                : await packagingCheck(cwd, resultsFolder);
            if (suite.evidence) suite.evidence = join(name, suite.evidence);
        } else suite = await rust(name);
    } catch (error) {
        suite = { result: 'FAIL', durationMs: null, errors: [error.message] };
    }
    if (suite.errors) suite.errors = suite.errors.map(sanitize);
    report.suites.push({ name, kind, ...suite });
    for (const [status, count] of Object.entries(suite.counts ?? { [suite.result === 'PASS' ? 'passed'
        : suite.result === 'FAIL' ? 'failed' : 'unverified']: 1 })) report.counts[status] += count;
}

try {
    const [git, status, cargo] = await Promise.all([
        run('git', ['rev-parse', 'HEAD'], { cwd }),
        run('git', ['status', '--porcelain=v1', '-z', '-uall'], { cwd }),
        run('cargo', ['--version'], { cwd }),
    ]);
    if ([git, status, cargo].some(result => result.code !== 0)) throw new Error('Cannot identify Git revision and toolchain');
    report.revision = git.stdout.trim();
    report.dirty = Boolean(status.stdout);
    const hash = createHash('sha256').update(status.stdout);
    const patch = await run('git', ['diff', '--binary', 'HEAD', '--', '.', ':!audit-egm'], { cwd });
    assertMetadata(patch.code === 0);
    hash.update(patch.stdout);
    const files = await run('git', ['ls-files', '--others', '--exclude-standard', '-z', '--', '.', ':!audit-egm'], { cwd });
    assertMetadata(files.code === 0);
    for (const path of files.stdout.split('\0').filter(Boolean).sort()) hash.update(path).update(await readFile(join(cwd, path)));
    report.workspaceFingerprint = hash.digest('hex');
    report.toolchain.cargo = cargo.stdout.trim();
    const selected = filter ? [filter] : names.filter(name => name !== 'packaging-rejects-harness');
    if (!filter && names.includes('packaging-rejects-harness')) report.limitations.push('Packaging check is opt-in via --case packaging-rejects-harness.');
    for (const name of selected) {
        if (interrupted) break;
        if (name === 'rust' && selected.includes('harness_disk_gate')) {
            // The directed tests are repeated inside the full Rust total. Keep both
            // suite reports, and total the full suite separately from their overlap.
            report.limitations.push('Directed Rust cases are included again in the complete Rust suite.');
        }
        await record(name);
    }
    report.result = interrupted || report.suites.some(suite => suite.result === 'FAIL') ? 'FAIL'
        : report.suites.some(suite => suite.result === 'UNVERIFIED') ? 'UNVERIFIED' : 'PASS';
} catch (error) {
    report.limitations.push(sanitize(error.message));
} finally {
    await stopAll();
    if (interrupted) report.limitations.push('Run interrupted.');
    await writeFile(join(folder, 'report.json'), JSON.stringify(report, null, 2) + '\n');
    await writeFile(join(folder, 'report.md'), markdown(report));
    process.stdout.write(`${report.result} — ${join(folder, 'report.json')}\n`);
    process.exitCode = report.result === 'PASS' ? 0 : report.result === 'UNVERIFIED' ? 2 : 1;
    process.off('SIGINT', interrupt);
    process.off('SIGTERM', interrupt);
}

function assertMetadata(valid) {
    if (!valid) throw new Error(`Could not capture workspace fingerprint for ${relative(cwd, process.cwd()) || 'checkout'}`);
}
