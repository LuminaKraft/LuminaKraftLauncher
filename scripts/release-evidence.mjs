import { createHash, createPublicKey, verify } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { copyFile, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { basename, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createRequire } from 'node:module';

const load = createRequire(import.meta.url);
const json = async (path) => JSON.parse(await readFile(path, 'utf8'));
const packageInfo = await json('package.json');
const { version, isPrerelease } = packageInfo;
const { GITHUB_REF_NAME: tag, GITHUB_REPOSITORY: repo, GITHUB_SHA: commit } = process.env;
const platforms = {
  'windows-x86_64': ['windows-final', 'LuminaKraft.Launcher_VERSION_x64-setup.exe'],
  'linux-x86_64': ['build-linux', 'LuminaKraft.Launcher_VERSION_amd64.AppImage'],
  'darwin-aarch64': ['build-mac-arm', 'LuminaKraft.Launcher_aarch64.app.tar.gz'],
  'darwin-x86_64': ['build-mac-x64', 'LuminaKraft.Launcher_x64.app.tar.gz'],
};
const diskImages = {
  'build-mac-arm': 'LuminaKraft.Launcher_VERSION_aarch64.dmg',
  'build-mac-x64': 'LuminaKraft.Launcher_VERSION_x64.dmg',
};
const versioned = (name) => name.replace('VERSION', version);
const isSafeName = (name) => /^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(name);
const safePath = (folder, name) => {
  if (!isSafeName(name)) throw new Error('Invalid release filename');
  return join(folder, name);
};
const assert = (condition, message) => { if (!condition) throw new Error(message); };

async function hashFile(path, algorithm = 'sha256') {
  const hash = createHash(algorithm);
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest();
}

function validateRelease() {
  assert(/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version) && tag === 'v' + version, 'Release tag/version mismatch');
  assert(isPrerelease === version.includes('-'), 'Prerelease flag disagrees with version');
  assert(/^[a-zA-Z0-9_.-]+\/[a-zA-Z0-9_.-]+$/.test(repo), 'Invalid release repository');
}

async function inventory(folder, manifest = 'inventory.json') {
  const files = Object.create(null);
  for (const entry of (await readdir(folder, { withFileTypes: true })).sort((a, b) => a.name.localeCompare(b.name, 'en'))) {
    if (entry.name === manifest) continue;
    assert(entry.isFile(), 'Unexpected release directory entry');
    files[entry.name] = (await hashFile(safePath(folder, entry.name))).toString('hex');
  }
  return files;
}

async function verifyInventory(folder) {
  const expected = await json(join(folder, 'inventory.json'));
  assert(expected.commit === commit && expected.tag === tag, 'Artifact came from a different ref');
  const actual = await inventory(folder);
  assert(JSON.stringify(expected.files) === JSON.stringify(actual), 'Artifact inventory mismatch');
}

async function singleFile(folder, suffix) {
  const names = (await readdir(folder)).filter((name) => name.endsWith(suffix));
  assert(names.length === 1, 'Expected exactly one ' + suffix + ' in ' + folder);
  return join(folder, names[0]);
}

async function collect(id, target) {
  const bundle = join('src-tauri', 'target', target, 'release', 'bundle');
  await mkdir('ci-build', { recursive: true });
  const image = async (directory, suffix, name) => copyFile(await singleFile(join(bundle, directory), suffix), join('ci-build', versioned(name)));
  if (id === 'linux') {
    await image('appimage', '.AppImage', platforms['linux-x86_64'][1]);
  } else if (id === 'windows') {
    await image('nsis', '-setup.exe', platforms['windows-x86_64'][1]);
  } else if (id === 'mac-arm' || id === 'mac-x64') {
    await image('dmg', '.dmg', diskImages['build-' + id]);
    const app = await singleFile(join(bundle, 'macos'), '.app');
    const archive = platforms[id === 'mac-arm' ? 'darwin-aarch64' : 'darwin-x86_64'][1];
    const tar = spawnSync('tar', ['-czf', join('ci-build', archive), '-C', join(bundle, 'macos'), basename(app)], {
      env: { ...process.env, COPYFILE_DISABLE: '1' }, stdio: 'inherit',
    });
    if (tar.error) throw tar.error;
    assert(tar.status === 0, 'Unable to archive macOS app');
  } else {
    throw new Error('Unknown platform ' + id);
  }
}

async function assemble() {
  validateRelease();
  await mkdir('release-out');
  const windowsEvidence = ['windows-signing.txt', 'windows-toolchain.json'].map((name) => ['windows-final', name]);
  for (const [source, name] of [...Object.values(platforms), ...Object.entries(diskImages), ...windowsEvidence]) {
    const folder = join('ci-artifacts', source);
    await verifyInventory(folder);
    const file = versioned(name);
    await copyFile(safePath(folder, file), safePath('release-out', file));
  }
}

const decode = (value) => Buffer.from(value.trim(), 'base64');
const minisignLines = (value) => decode(value).toString().trimEnd().split(/\r?\n/);

export async function verifyUpdaterSignature(path, pubkey, signature, expectedVersion) {
  const key = decode(minisignLines(pubkey)[1] ?? '');
  const lines = minisignLines(signature);
  const packet = decode(lines[1] ?? '');
  const prefix = 'trusted comment: ';
  const comment = lines[2] ?? '';
  const global = decode(lines[3] ?? '');
  assert(key.length === 42 && key.subarray(0, 2).toString() === 'Ed' && packet.length === 74 &&
    packet.subarray(0, 2).toString() === 'ED' && packet.subarray(2, 10).equals(key.subarray(2, 10)) &&
    lines.length === 4 && global.length === 64 && comment.startsWith(prefix), 'Invalid Minisign encoding');
  const der = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), key.subarray(10)]);
  const publicKey = createPublicKey({ key: der, type: 'spki', format: 'der' });
  const sig = packet.subarray(10);
  assert(verify(null, await hashFile(path, 'blake2b512'), publicKey, sig), 'Invalid Tauri updater signature');
  assert(verify(null, Buffer.concat([sig, Buffer.from(comment.slice(prefix.length))]), publicKey, global),
    'Invalid Minisign trusted comment signature');
  if (expectedVersion !== undefined) {
    const versions = comment.slice(prefix.length).split('\t').filter((field) => field.startsWith('version:'));
    assert(versions.length === 1 && versions[0] === 'version:' + expectedVersion, 'Updater signature does not bind the release version');
  }
}

async function expectedPlatforms(folder) {
  const config = await json('src-tauri/tauri.conf.json');
  const result = {};
  assert(version === config.version, 'Package and Tauri versions disagree');
  if (!isPrerelease) assert(config.bundle?.windows?.allowDowngrades === false, 'Stable Windows configuration allows downgrades');
  for (const [platform, [, rawName]] of Object.entries(platforms)) {
    const file = versioned(rawName);
    const path = safePath(folder, file);
    const signature = (await readFile(path + '.sig', 'utf8')).trim();
    await verifyUpdaterSignature(path, config.plugins.updater.pubkey, signature, version);
    result[platform] = { signature, url: ['https://github.com', repo, 'releases/download', tag, file].join('/') };
  }
  return result;
}

async function windowsToolchain(folder) {
  const pin = JSON.parse(await readFile(new URL('./windows-toolchain-pin.json', import.meta.url), 'utf8'));
  const measured = await json(join(folder, 'windows-toolchain.json'));
  const actual = Object.entries(measured.files ?? {});
  assert(measured.tauri_cli === pin.tauri_cli && measured.nsis_version === pin.nsis_version &&
    actual.length === Object.keys(pin.files).length &&
    actual.every(([path, hash]) => Object.hasOwn(pin.files, path) && pin.files[path] === hash),
  'Windows toolchain evidence does not match the reviewed pin');
  return { pin, measured };
}

export async function writeSbom(folder, signing) {
  // Lockfile inventory includes development and platform-specific packages. Describe that scope in the SBOM.
  const npm = await json('package-lock.json');
  const lock = await readFile('src-tauri/Cargo.lock', 'utf8');
  const packages = [];
  function add(name, packageVersion, ecosystem, url, comment, checksum) {
    packages.push({
      SPDXID: 'SPDXRef-Package-' + (packages.length + 1), name, versionInfo: packageVersion,
      downloadLocation: url ?? 'NOASSERTION', filesAnalyzed: false,
      licenseConcluded: 'NOASSERTION', licenseDeclared: 'NOASSERTION', copyrightText: 'NOASSERTION',
      ...(ecosystem ? { externalRefs: [{ referenceCategory: 'PACKAGE-MANAGER', referenceType: 'purl',
        referenceLocator: 'pkg:' + ecosystem + '/' + name.replace('@', '%40') + '@' + packageVersion }] } : {}),
      ...(comment ? { comment } : {}),
      ...(checksum ? { checksums: [{ algorithm: 'SHA256', checksumValue: checksum }] } : {}),
    });
  }
  for (const [key, value] of Object.entries(npm.packages)) {
    if (key && value.version) add(value.name ?? key.split('node_modules/').at(-1), value.version, 'npm', value.resolved,
      value.dev ? 'Development dependency' : 'JavaScript lockfile');
  }
  for (const section of lock.split('[[package]]').slice(1)) {
    const name = /^name = "([^"]+)"$/m.exec(section)?.[1];
    const packageVersion = /^version = "([^"]+)"$/m.exec(section)?.[1];
    assert(name && packageVersion, 'Unrecognized Cargo.lock package');
    add(name, packageVersion, 'cargo', /^source = "registry:/m.test(section) ?
      'https://crates.io/api/v1/crates/' + name + '/' + packageVersion + '/download' : undefined,
    name === 'lyceris' ? 'Vendored security revision from upstream 1.1.3' : 'Cargo lockfile');
  }
  const { pin, measured } = await windowsToolchain(folder);
  add('NSIS', measured.nsis_version, undefined, pin.nsis_source,
    'Windows compile tool. Verified makensis.exe SHA-256: ' + measured.files['makensis.exe'],
    pin.nsis_archive_sha256);
  add('nsis_tauri_utils', pin.tauri_plugin_version, undefined, pin.tauri_plugin_source,
    'Tauri installer plugin verified in the Windows toolchain',
    measured.files['Plugins/x86-unicode/additional/nsis_tauri_utils.dll']);
  add('Microsoft WebView2 Evergreen bootstrapper', '10fd2720374297d0', undefined,
    'https://developer.microsoft.com/microsoft-edge/webview2/', 'Embedded Windows prerequisite. Version field is the leading SHA-256.');
  const sbom = {
    spdxVersion: 'SPDX-2.3', dataLicense: 'CC0-1.0', SPDXID: 'SPDXRef-DOCUMENT',
    name: 'LuminaKraft Launcher ' + version,
    documentNamespace: 'https://github.com/' + repo + '/sbom/' + commit + '/' + (process.env.GITHUB_RUN_ID ?? 'local') + '-' + (process.env.GITHUB_RUN_ATTEMPT ?? '1'),
    creationInfo: { created: new Date().toISOString().replace(/\.\d{3}Z$/, 'Z'), creators: ['Tool: LuminaKraft release evidence'] },
    documentDescribes: packages.map((entry) => entry.SPDXID), packages,
    comment: 'Locked Rust and JavaScript dependency inventory, including build dependencies and Windows prerequisites. Windows signing mode: ' + signing,
  };
  await writeFile(join(folder, 'release.spdx.json'), JSON.stringify(sbom, null, 2) + '\n');
}

async function finalize(folder) {
  validateRelease();
  const signing = (await readFile(join(folder, 'windows-signing.txt'), 'utf8')).trim();
  assert(['authenticode', 'unsigned-exception'].includes(signing), 'Missing Windows signing status');
  const manifest = {
    version,
    notes: load('./generate-release-description.cjs').generateReleaseDescription(version, isPrerelease)
      + (signing === 'unsigned-exception' ? '\n\nWindows installer has no Authenticode signature.' : ''),
    pub_date: new Date().toISOString(), platforms: await expectedPlatforms(folder),
  };
  await writeFile(join(folder, 'latest.json'), JSON.stringify(manifest, null, 2) + '\n');
  await writeSbom(folder, signing);
  const files = await inventory(folder, 'SHA256SUMS.txt');
  await writeFile(join(folder, 'SHA256SUMS.txt'), Object.entries(files).map(([name, hash]) => hash + '  ' + name + '\n').join(''));
}

async function verifyFinal(folder) {
  validateRelease();
  const hashList = await readFile(join(folder, 'SHA256SUMS.txt'), 'utf8');
  const expected = new Map(hashList.trimEnd().split('\n').map((line) => {
    const match = /^([0-9a-f]{64})  ([A-Za-z0-9][A-Za-z0-9._-]*)$/.exec(line);
    assert(match, 'Bad SHA256SUMS line');
    return [match[2], match[1]];
  }));
  const files = await inventory(folder, 'SHA256SUMS.txt');
  const installers = Object.values(platforms).map(([, name]) => versioned(name));
  const required = [
    ...installers, ...installers.map((name) => name + '.sig'),
    ...Object.values(diskImages).map(versioned), 'windows-signing.txt', 'windows-toolchain.json', 'latest.json', 'release.spdx.json',
  ];
  assert(Object.keys(files).length === required.length && required.every((name) => Object.hasOwn(files, name)), 'Unexpected or missing release asset');
  assert(Object.keys(files).length === expected.size && Object.entries(files).every(([name, hash]) => expected.get(name) === hash), 'Release SHA-256 mismatch');
  await windowsToolchain(folder);
  const manifest = await json(join(folder, 'latest.json'));
  assert(manifest.version === version && Number.isFinite(Date.parse(manifest.pub_date)) &&
    JSON.stringify(manifest.platforms) === JSON.stringify(await expectedPlatforms(folder)), 'Release manifest mismatch');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [command, arg, target] = process.argv.slice(2);
  if (command === 'build-config') {
    const bundle = { createUpdaterArtifacts: false };
    if (process.platform === 'win32') bundle.useLocalToolsDir = true;
    await writeFile('src-tauri/ci-no-updater.json', JSON.stringify({ bundle }) + '\n');
  } else if (command === 'collect') {
    await collect(arg, target);
  } else if (command === 'inventory') {
    await writeFile(join(arg, 'inventory.json'), JSON.stringify({ commit, tag, files: await inventory(arg) }) + '\n');
  } else if (command === 'verify-inventory') {
    await verifyInventory(arg);
  } else if (command === 'assemble') {
    await assemble();
  } else if (command === 'finalize') {
    await finalize('release-out');
  } else if (command === 'verify') {
    await verifyFinal(arg || 'release-out');
  } else {
    throw new Error('Unknown release evidence command ' + command);
  }
}
