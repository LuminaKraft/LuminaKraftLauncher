/* global process, Buffer */
import assert from 'node:assert/strict';
import { copyFile, cp, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { isAbsolute, join, relative, resolve, sep } from 'node:path';
import { environment, run } from './process.mjs';

const marker = Buffer.from('LK_LOCAL_TEST_HARNESS_V1');
const packageName = 'luminakraft-launcher';

export async function assertLoopbackOnly() {
    if (process.platform !== 'win32') throw new Error('Windows is required');
    const query = "$ErrorActionPreference='Stop'; $net=@(Get-NetIPAddress | Where-Object { $_.IPAddress -notin @('127.0.0.1','::1') -and $_.AddressState -in @('Preferred','Deprecated') }); $up=@(Get-NetAdapter -IncludeHidden | Where-Object Status -eq 'Up'); if ($net.Count -ne 0 -or $up.Count -ne 0) { exit 3 }";
    const result = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', query], { timeoutMs: 12000 });
    if (result.code !== 0 || result.interrupted) throw new Error('Loopback-only Windows isolation could not be verified');
}

function cargoExecutable(output, target, test) {
    const artifacts = output.split(/\r?\n/).flatMap(line => {
        try { return [JSON.parse(line)]; } catch { return []; }
    }).filter(row => row.reason === 'compiler-artifact' && row.target.name === packageName
        && row.target.kind.includes('bin') && row.profile.test === test && row.executable);
    assert.equal(artifacts.length, 1, 'Expected one launcher executable from Cargo');
    const value = resolve(artifacts[0].executable);
    const subpath = relative(target, value);
    assert.ok(subpath && subpath !== '..' && !subpath.startsWith(`..${sep}`) && !isAbsolute(subpath),
        'Executable outside the temporary target');
    return value;
}

export async function rustArtifact({ cwd, target, release, test, evidence, config }) {
    const args = test ? ['test', '--no-run'] : ['build'];
    const result = await run('cargo', [...args, '--locked', '--offline', '--bin', packageName, '--message-format=json', ...(release ? ['--release'] : [])], {
        cwd: join(cwd, 'src-tauri'), env: environment({
            CARGO_TARGET_DIR: target, ...(config ? { TAURI_CONFIG: JSON.stringify(config) } : {}),
        }),
        evidence, timeoutMs: 900000,
    });
    assert.ok(result.code === 0 && !result.interrupted, 'Cargo artifact build failed');
    return cargoExecutable(result.stdout, target, test);
}

export async function packagingCheck(cwd, folder) {
    const started = Date.now();
    const evidence = 'packaging.log';
    const checks = [];
    const finish = async (result, errors = []) => {
        await writeFile(join(folder, evidence), checks.join('\n') + '\n');
        return { result, evidence, errors, durationMs: Date.now() - started };
    };
    if (process.platform !== 'win32') return finish('UNVERIFIED', ['Windows toolchain required']);
    const frontend = join(folder, 'inert');
    const project = join(folder, 'project');
    const source = join(cwd, 'src-tauri');
    const fixtureSource = join(project, 'src-tauri');
    await mkdir(frontend);
    await mkdir(fixtureSource, { recursive: true });
    await writeFile(join(frontend, 'index.html'), '<!doctype html><title>Packaging fixture</title>');
    const config = {
        build: { frontendDist: frontend, beforeBuildCommand: '', beforeBundleCommand: '' },
        bundle: { targets: ['nsis'], createUpdaterArtifacts: false },
    };
    const configPath = join(folder, 'inert-config.json');
    await writeFile(configPath, JSON.stringify(config));
    try {
        // The Tauri CLI may normalize the Cargo manifest. Keep every CLI write
        // in a disposable copy instead of allowing it to edit the checkout.
        await copyFile(join(cwd, 'package.json'), join(project, 'package.json'));
        const inputs = ['Cargo.toml', 'Cargo.lock', 'build.rs', 'src', 'capabilities', 'icons', 'tests'];
        const platformConfigs = (await readdir(source)).filter(name => /^tauri(?:\.[a-z]+)?\.conf\.json$/.test(name));
        for (const name of [...inputs, ...platformConfigs]) {
            await cp(join(source, name), join(fixtureSource, name), { recursive: true });
        }
        const cli = [join(cwd, 'node_modules', '@tauri-apps', 'cli', 'tauri.js')];
        for (const [label, release] of [['debug', false], ['release', true]]) {
            const target = join(folder, `smoke-${label}`);
            const probe = await run(process.execPath, [...cli, 'build', ...(!release ? ['--debug'] : []), '--bundles', 'nsis', '--ignore-version-mismatches',
                '--features', 'e2e-harness', '--config', configPath, '--ci', '--no-sign'], {
                cwd: project, env: environment({ CARGO_TARGET_DIR: target }), evidence: join(folder, `smoke-${label}.log`),
            });
            assert.ok(probe.code !== 0 && !probe.interrupted && /does not contain this feature|does not have (?:the|these) feature|none of the selected packages contains this feature/i.test(probe.stderr),
                `Unexpected feature smoke-test outcome in ${label}`);
            checks.push(`${label}: unavailable Cargo feature confirmed; smoke check`);
        }
        let networkLimit;
        for (const [label, release] of [['debug', false], ['release', true]]) {
            const testTarget = join(folder, `libtest-target-${label}`);
            const harness = await rustArtifact({ cwd: project, target: testTarget, release, test: true, config, evidence: join(folder, `libtest-${label}.log`) });
            assert.ok((await readFile(harness)).includes(marker), 'Missing positive harness marker');
            try { await assertLoopbackOnly(); } catch (error) { networkLimit = error.message; }
            if (!networkLimit) {
                const result = await run(process.execPath, [...cli, 'bundle', ...(!release ? ['--debug'] : []), '--bundles', 'nsis',
                    '--config', configPath, '--ci', '--no-sign'], {
                    cwd: project, env: environment({ CARGO_TARGET_DIR: testTarget }), evidence: join(folder, `bundle-${label}.log`),
                });
                const output = result.stdout + result.stderr;
                assert.ok(result.code !== 0 && !result.interrupted && /luminakraft-launcher\.exe/i.test(output)
                    && /not find|not found|does not exist|not exist|cannot find/i.test(output), `Missing-ordinary-binary rejection not demonstrated in ${label}`);
                const files = await readdir(testTarget, { recursive: true });
                assert.ok(!files.some(file => /(?:^|[\\/])bundle[\\/].*\.(msi|exe|zip|sig)$/i.test(file)), 'Unexpected installer artifact');
                checks.push(`${label}: bundler rejected the libtest-only target`);
            }
            const ordinary = await rustArtifact({
                cwd: project, target: testTarget, release, test: false, config,
                evidence: join(folder, `ordinary-${label}.log`),
            });
            assert.notEqual(ordinary, harness);
            assert.ok(!(await readFile(ordinary)).includes(marker), 'Harness marker in normal launcher');
            checks.push(`${label}: ordinary binary lacked the harness marker found in libtest`);
        }
        return networkLimit ? finish('UNVERIFIED', [networkLimit, 'Direct bundle attempts require the isolated Windows environment']) : finish('PASS');
    } catch (error) {
        return finish('FAIL', [error.message]);
    }
}
