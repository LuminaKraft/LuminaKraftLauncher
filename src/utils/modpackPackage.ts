// How a modpack ZIP is read when it is published. The same rules as the installer
// (`src-tauri/src/modpack/layout.rs`): keep the two in step.
import JSZip from 'jszip';
import { addSelectedToZip, type DroppedFile } from './droppedFiles';

export type PackageFormat = 'modrinth' | 'curseforge' | 'plain';

const INSTANCE_DIRS = ['mods', 'config', 'defaultconfigs', 'resourcepacks', 'shaderpacks', 'kubejs', 'scripts', 'saves', 'data', 'local'];
const CONTENT_DIRS = ['mods', 'config', 'defaultconfigs', 'resourcepacks', 'shaderpacks', 'kubejs', 'scripts'];

const isOneOf = (part: string, names: string[]) => names.includes(part.toLowerCase());
const isJar = (path: string) => path.toLowerCase().endsWith('.jar');
export const isInside = (path: string, folder: string) => path.toLowerCase().startsWith(`${folder.toLowerCase()}/`);

/** The overrides folder a CurseForge manifest declares (`overrides` when it says nothing) */
export function overridesDir(manifest?: { overrides?: unknown } | null): string {
  const folder = manifest?.overrides;
  if (typeof folder !== 'string') return 'overrides';
  const path = folder.replace(/\\/g, '/');
  const safe = !path.includes(':') && !path.includes('\0') && path.split('/').every(part => part !== '' && part !== '.' && part !== '..');
  return safe ? path : 'overrides';
}

function checkPlain(files: string[]): string | null {
  const hasRootMods = files.some(file => isInside(file, 'mods') && isJar(file));
  // Next to a mods/ folder a loose JAR is an extra (an installer); alone, it is the mods
  const loose = files.find(file => !hasRootMods && !file.includes('/') && isJar(file));
  if (loose) return `${loose} is at the root of the ZIP; mods must be inside mods/`;

  const top = files[0]?.includes('/') ? files[0].split('/')[0] : undefined;
  const singleFolder = top !== undefined && files.every(file => file.startsWith(`${top}/`)) ? top : undefined;

  for (const file of files) {
    const parts = file.split('/');
    if (parts.length < 2 || isOneOf(parts[0], INSTANCE_DIRS)) continue;
    const isManifest = isOneOf(parts[1], ['manifest.json', 'modrinth.index.json']);
    const wrappedContent = singleFolder === parts[0] && (isManifest || isOneOf(parts[1], CONTENT_DIRS));
    const wrappedMods = !hasRootMods
      && ((parts.length === 2 && (isJar(file) || isManifest))
        || (parts.length > 2 && isOneOf(parts[1], ['mods']) && isJar(file)));
    if (wrappedContent || wrappedMods) {
      return `the pack is wrapped in the folder "${parts[0]}" (${file}); zip its contents, not the folder`;
    }
  }
  return null;
}

function checkManifestPack(files: string[], overrides: string[]): string | null {
  const inOverrides = (file: string) => overrides.some(folder => isInside(file, folder));
  const hasOverrides = files.some(inOverrides);
  for (const file of files) {
    if (inOverrides(file) || isInside(file, 'server-overrides')) continue;
    const parents = file.split('/').slice(0, -1);
    const strayMod = isJar(file) && parents.some(part => isOneOf(part, ['mods']));
    const lostContent = !hasOverrides && parents.some(part => isOneOf(part, CONTENT_DIRS));
    if (strayMod || lostContent) {
      return `${file} is outside the overrides folder "${overrides[0]}" and would not be installed`;
    }
  }
  return null;
}

const canonicalTop = (path: string) => {
  const slash = path.indexOf('/');
  const top = path.slice(0, slash);
  return slash > 0 && isOneOf(top, CONTENT_DIRS) ? top.toLowerCase() + path.slice(slash) : path;
};

/** Two entries of one instance folder that would be installed as the same file */
function checkCollisions(files: string[], folder?: string): string | null {
  const seen = new Map<string, string>();
  for (const file of files) {
    if (folder !== undefined && !isInside(file, folder)) continue;
    const key = canonicalTop(folder === undefined ? file : file.slice(folder.length + 1));
    const other = seen.get(key);
    if (other !== undefined) return `${other} and ${file} would be the same file`;
    seen.set(key, file);
  }
  return null;
}

/** Why the installer would refuse this ZIP, or null when it can read it */
export function checkPackageLayout(entries: string[], format: PackageFormat, overrides = 'overrides'): string | null {
  const files = entries
    .map(name => name.replace(/\\/g, '/').replace(/^(\.\/)+/, ''))
    .filter(name => !name.endsWith('/') && !name.startsWith('__MACOSX/') && !name.endsWith('.DS_Store'));
  if (format === 'plain') return checkCollisions(files) ?? checkPlain(files);
  const folders = format === 'modrinth' ? ['overrides', 'client-overrides'] : [overrides];
  return folders.map(folder => checkCollisions(files, folder)).find(problem => problem !== null)
    ?? checkManifestPack(files, folders);
}

const isText = (value: unknown) => typeof value === 'string';
const isNumber = (value: unknown) => Number.isInteger(value);
const isObject = (value: unknown): value is Record<string, any> => typeof value === 'object' && value !== null && !Array.isArray(value);

/** The fields the installer cannot do without (`curseforge/types.rs`, `modrinth/types.rs`) */
export function checkManifest(manifest: unknown, format: 'curseforge' | 'modrinth'): string | null {
  if (!isObject(manifest)) return 'the manifest is not a JSON object';
  const m = manifest;
  if (!isText(m.name) || !Array.isArray(m.files)) return 'the manifest lacks "name" or "files"';

  if (format === 'modrinth') {
    if (!isNumber(m.formatVersion) || !isText(m.versionId)) return 'the manifest lacks "formatVersion" or "versionId"';
    if (m.game !== 'minecraft') return 'this modpack is not for Minecraft';
    const dependencies = isObject(m.dependencies) ? m.dependencies : {};
    if (!isText(dependencies.minecraft)) return 'the manifest names no Minecraft version';
    if (!['forge', 'neoforge', 'fabric-loader', 'quilt-loader'].some(name => isText(dependencies[name]))) {
      return 'the manifest names no modloader';
    }
    const bad = m.files.some((file: any) => !isObject(file) || !isText(file.path) || !isText(file.hashes?.sha1)
      || !Array.isArray(file.downloads) || !isNumber(file.fileSize)
      || file.path.replace(/[. ]+$/, '').toLowerCase() === 'instance.json'
      || file.path.replace(/\\/g, '/').split('/').some((part: string) => part === '' || part === '.' || part === '..' || part.includes(':')));
    if (bad) return 'the manifest has an incomplete or unsafe file entry';
    const paths = m.files.map((file: any) => canonicalTop(file.path).toLowerCase());
    return new Set(paths).size === paths.length ? null : 'the manifest lists a file twice';
  }

  if (!isText(m.manifestType) || !isNumber(m.manifestVersion) || !isText(m.version)) {
    return 'the manifest lacks "manifestType", "manifestVersion" or "version"';
  }
  if (!isText(m.overrides) || overridesDir(m) !== m.overrides.replace(/\\/g, '/')) return 'the manifest has no usable "overrides" folder';
  if (!isText(m.minecraft?.version) || !Array.isArray(m.minecraft?.modLoaders)) return 'the manifest lacks "minecraft"';
  const loaders: any[] = m.minecraft.modLoaders;
  if (loaders.some(loader => !isText(loader?.id) || typeof loader?.primary !== 'boolean')) return 'the manifest has an incomplete modloader';
  const loader = loaders.find(item => item.primary) ?? loaders[0];
  if (!loader?.id.includes('-')) return 'the manifest names no modloader';
  const bad = m.files.some((file: any) => !isNumber(file?.projectID) || !isNumber(file?.fileID) || typeof file?.required !== 'boolean');
  return bad ? 'the manifest has an incomplete file entry' : null;
}

export async function readPackageShape(zip: JSZip): Promise<{ format: PackageFormat; overrides: string }> {
  if (zip.file('modrinth.index.json')) return { format: 'modrinth', overrides: 'overrides' };
  const manifest = zip.file('manifest.json');
  if (!manifest) return { format: 'plain', overrides: 'overrides' };
  return { format: 'curseforge', overrides: overridesDir(JSON.parse(await manifest.async('text'))) };
}

/**
 * The ZIP to upload: the selected one plus the files added in the form. Used by both
 * publishing and editing. It throws instead of falling back to the original, which would
 * publish a version without those files.
 */
export async function prepareModpackZip(
  zipFile: File,
  addedFiles: Iterable<File> = [],
  droppedFiles: DroppedFile[] = [],
): Promise<File> {
  const added = Array.from(addedFiles);
  if (added.length === 0 && !droppedFiles.some(file => file.selected)) return zipFile;

  const zip = new JSZip();
  await zip.loadAsync(await zipFile.arrayBuffer());
  const { format, overrides } = await readPackageShape(zip);
  const prefix = format === 'plain' ? '' : `${overrides}/`;

  for (const file of added) {
    const folder = file.name.endsWith('.jar') ? 'mods' : file.name.endsWith('.zip') ? 'resourcepacks' : null;
    if (!folder) throw new Error(`Unsupported file type: ${file.name}`);
    zip.file(`${prefix}${folder}/${file.name}`, await file.arrayBuffer());
  }
  await addSelectedToZip(zip, droppedFiles, prefix);

  const problem = checkPackageLayout(Object.keys(zip.files), format, overrides);
  if (problem) throw new Error(problem);

  const blob = await zip.generateAsync({ type: 'blob' });
  return new File([blob], zipFile.name, { type: 'application/zip' });
}
