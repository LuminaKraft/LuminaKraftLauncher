import assert from 'node:assert/strict';
import { Buffer } from 'node:buffer';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import process from 'node:process';
import test from 'node:test';
import { URL } from 'node:url';
import { verifyUpdaterSignature } from '../../scripts/release-evidence.mjs';

const b64 = (bytes) => Buffer.from(bytes).toString('base64');

function fixtureSigner() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const keyId = Buffer.alloc(8, 41);
  const rawKey = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32);
  const pubkey = b64('untrusted comment: fixture\n' + b64(Buffer.concat([Buffer.from('Ed'), keyId, rawKey])) + '\n');
  function signData(data, version) {
    const signature = sign(null, createHash('blake2b512').update(data).digest(), privateKey);
    const packet = Buffer.concat([Buffer.from('ED'), keyId, signature]);
    const comment = 'timestamp:0' + (version === undefined ? '' : '\tversion:' + version);
    const global = sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey);
    return b64(['untrusted comment: fixture', b64(packet), 'trusted comment: ' + comment, b64(global), ''].join('\n'));
  }
  return { pubkey, signData };
}

test('accepts the signed payload and rejects changed bytes, key or trusted comment', async () => {
  const temp = await mkdtemp(join(tmpdir(), 'release-evidence-'));
  try {
    const data = Buffer.from('synthetic updater artifact');
    const file = join(temp, 'updater');
    const { publicKey, privateKey } = generateKeyPairSync('ed25519');
    const keyId = Buffer.alloc(8, 41);
    const rawKey = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32);
    const encodedKey = b64('untrusted comment: fixture\n' + b64(Buffer.concat([Buffer.from('Ed'), keyId, rawKey])) + '\n');
    const contentSignature = sign(null, createHash('blake2b512').update(data).digest(), privateKey);
    const packet = Buffer.concat([Buffer.from('ED'), keyId, contentSignature]);
    const comment = 'timestamp:0';
    const commentSignature = sign(null, Buffer.concat([contentSignature, Buffer.from(comment)]), privateKey);
    const encodeSignature = (text) => b64(
      ['untrusted comment: fixture', b64(packet), 'trusted comment: ' + text, b64(commentSignature), ''].join('\n'),
    );

    await writeFile(file, data);
    await verifyUpdaterSignature(file, encodedKey, encodeSignature(comment));
    await assert.rejects(verifyUpdaterSignature(file, encodedKey, encodeSignature('timestamp:1')), /trusted comment/);
    const otherKey = b64('untrusted comment: fixture\n' + b64(Buffer.concat([Buffer.from('Ed'), keyId, Buffer.alloc(32)])));
    await assert.rejects(verifyUpdaterSignature(file, otherKey, encodeSignature(comment)), /Invalid Tauri updater signature/);
    await writeFile(file, Buffer.from('different unsigned data'));
    await assert.rejects(verifyUpdaterSignature(file, encodedKey, encodeSignature(comment)), /Invalid Tauri updater signature/);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});

test('builds a complete pinned manifest and rejects a missing platform asset', async () => {
  const temp = await mkdtemp(join(tmpdir(), 'release-matrix-'));
  const source = new URL('../../', import.meta.url);
  const assets = join(temp, 'release-out');
  const version = '0.0.1';
  const env = {
    ...process.env, GITHUB_REF_NAME: 'v' + version, GITHUB_REPOSITORY: 'example/fixture',
    GITHUB_SHA: '0'.repeat(40),
  };
  const run = (command) => spawnSync(process.execPath, ['scripts/release-evidence.mjs', command], {
    cwd: temp, env, encoding: 'utf8',
  });
  try {
    await mkdir(assets);
    await mkdir(join(temp, 'src-tauri'));
    await mkdir(join(temp, 'scripts'));
    for (const script of ['release-evidence.mjs', 'generate-release-description.cjs', 'windows-toolchain-pin.json']) {
      await copyFile(new URL('scripts/' + script, source), join(temp, 'scripts', script));
    }
    await writeFile(join(temp, 'package.json'), JSON.stringify({ version, isPrerelease: false }));
    await writeFile(join(temp, 'package-lock.json'), JSON.stringify({ packages: {} }));
    await writeFile(join(temp, 'CHANGELOG.md'), '## [0.0.1] - 2000-01-01\n\n- Fixture\n');
    await writeFile(join(temp, 'src-tauri/Cargo.lock'), '[[package]]\nname = "fixture"\nversion = "0.0.1"\n');
    const signer = fixtureSigner();
    const configPath = join(temp, 'src-tauri/tauri.conf.json');
    const tauriConfig = {
      version, bundle: { windows: { allowDowngrades: false } }, plugins: { updater: { pubkey: signer.pubkey } },
    };
    await writeFile(configPath, JSON.stringify(tauriConfig));
    const updaters = [
      'LuminaKraft.Launcher_0.0.1_x64-setup.exe', 'LuminaKraft.Launcher_0.0.1_amd64.AppImage',
      'LuminaKraft.Launcher_x64.app.tar.gz', 'LuminaKraft.Launcher_aarch64.app.tar.gz',
    ];
    for (const file of updaters) {
      const payload = Buffer.from('synthetic ' + file);
      await writeFile(join(assets, file), payload);
      await writeFile(join(assets, file + '.sig'), signer.signData(payload, version));
    }
    for (const arch of ['x64', 'aarch64']) {
      await writeFile(join(assets, 'LuminaKraft.Launcher_0.0.1_' + arch + '.dmg'), 'synthetic image');
    }
    await writeFile(join(assets, 'windows-signing.txt'), 'unsigned-exception');
    const pin = JSON.parse(await readFile(join(temp, 'scripts/windows-toolchain-pin.json'), 'utf8'));
    const proofPath = join(assets, 'windows-toolchain.json');
    const toolchain = { tauri_cli: pin.tauri_cli, nsis_version: pin.nsis_version, files: pin.files };
    await writeFile(proofPath, JSON.stringify({ ...toolchain, nsis_version: '3.11' }));
    let result = run('finalize');
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /Windows toolchain evidence does not match/);
    await writeFile(proofPath, JSON.stringify(toolchain));
    tauriConfig.bundle.windows.allowDowngrades = true;
    await writeFile(configPath, JSON.stringify(tauriConfig));
    result = run('finalize');
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /Stable Windows configuration allows downgrades/);
    tauriConfig.bundle.windows.allowDowngrades = false;
    await writeFile(configPath, JSON.stringify(tauriConfig));
    result = run('finalize');
    assert.equal(result.status, 0, result.stderr);
    result = run('verify');
    assert.equal(result.status, 0, result.stderr);
    const samplePath = join(assets, updaters[0]);
    await assert.rejects(verifyUpdaterSignature(samplePath, signer.pubkey,
      signer.signData(await readFile(samplePath), '0.0.2'), version), /does not bind the release version/);
    const manifest = JSON.parse(await readFile(join(assets, 'latest.json'), 'utf8'));
    const sbom = JSON.parse(await readFile(join(assets, 'release.spdx.json'), 'utf8'));
    const compiler = sbom.packages.find((entry) => entry.name === 'NSIS');
    assert.equal(compiler.versionInfo, pin.nsis_version);
    assert.deepEqual(compiler.checksums, [{ algorithm: 'SHA256', checksumValue: pin.nsis_archive_sha256 }]);
    assert.equal(Object.keys(manifest.platforms).length, 4);
    assert.match(manifest.notes, /has no Authenticode signature/);
    for (const entry of Object.values(manifest.platforms)) {
      assert.match(entry.url, /^https:\/\/github\.com\/example\/fixture\/releases\/download\/v0\.0\.1\//);
    }
    await rm(join(assets, 'LuminaKraft.Launcher_0.0.1_x64.dmg'));
    result = run('verify');
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /Unexpected or missing release asset/);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
});
