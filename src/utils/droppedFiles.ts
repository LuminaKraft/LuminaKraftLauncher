// Loose files and folders dropped when creating a modpack. Everything is checked by RELATIVE
// path before it can reach the ZIP, so a hostile folder name can never escape the instance.
import type JSZip from 'jszip';

/** Top-level folders of an instance that may be dropped */
export const ALLOWED_DIRS = [
  'mods', 'config', 'defaultconfigs', 'datapacks', 'resourcepacks',
  'shaderpacks', 'kubejs', 'scripts', 'emotes',
] as const;
/** Loose files accepted at the root: .jar goes to mods/, the rest to config/ */
export const LOOSE_EXTENSIONS = ['.jar', '.json', '.toml', '.cfg'];
const BLOCKED_EXTENSIONS = ['.exe', '.dll', '.bat', '.cmd', '.com', '.msi', '.scr', '.ps1', '.vbs', '.lnk', '.sh', '.jse', '.wsf'];
export const MAX_FILE_BYTES = 256 * 1024 * 1024;
export const MAX_TOTAL_BYTES = 1536 * 1024 * 1024;
export const MAX_FILES = 5000;
const MAX_PATH_LENGTH = 240;
const WINDOWS_RESERVED = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;

export type RejectReason =
  | 'unsafePath' | 'notAllowed' | 'blockedType' | 'fileTooLarge' | 'tooManyFiles' | 'totalTooLarge';

export interface RejectedFile { path: string; reason: RejectReason }

export interface DroppedFile {
  /** Path inside the instance, e.g. `mods/jei.jar` */
  path: string;
  file: File;
  selected: boolean;
}

const extOf = (name: string): string => {
  const i = name.lastIndexOf('.');
  return i < 0 ? '' : name.slice(i).toLowerCase();
};

/** Normalized relative path, or null when it is dangerous (`..`, absolute, drive letters, control chars...) */
export function sanitizeRelPath(raw: string): string | null {
  if (!raw || raw.length > MAX_PATH_LENGTH) return null;
  const normalized = raw.replace(/\\/g, '/');
  if (normalized.startsWith('/') || /^[a-zA-Z]:/.test(normalized)) return null;
  const parts = normalized.split('/');
  for (const p of parts) {
    // eslint-disable-next-line no-control-regex
    if (!p || p === '.' || p === '..' || /[\x00-\x1f<>:"|?*]/.test(p) || /[. ]$/.test(p) || WINDOWS_RESERVED.test(p)) return null;
  }
  return parts.join('/');
}

/**
 * Maps a dropped path to its place in the instance. A wrapper folder (the dropped folder
 * itself, e.g. `MyPack/mods/a.jar`) is removed when its child is a known folder.
 */
export function classifyDroppedPath(raw: string): { path: string } | { reason: RejectReason } {
  const clean = sanitizeRelPath(raw.replace(/^\/+/, ''));
  if (!clean) return { reason: 'unsafePath' };
  let parts = clean.split('/');
  const isDir = (p: string) => (ALLOWED_DIRS as readonly string[]).includes(p);
  if (parts.length > 2 && !isDir(parts[0]) && isDir(parts[1])) parts = parts.slice(1);
  const name = parts[parts.length - 1];
  if (BLOCKED_EXTENSIONS.includes(extOf(name))) return { reason: 'blockedType' };
  if (parts.length === 1) {
    const ext = extOf(name);
    if (!LOOSE_EXTENSIONS.includes(ext)) return { reason: 'notAllowed' };
    return { path: ext === '.jar' ? `mods/${name}` : `config/${name}` };
  }
  if (!isDir(parts[0])) return { reason: 'notAllowed' };
  return { path: parts.join('/') };
}

/** Applies the per-file, count and total limits. Pure, so it is easy to test. */
export function admit(
  candidates: { rawPath: string; file: File }[],
): { accepted: DroppedFile[]; rejected: RejectedFile[] } {
  const accepted: DroppedFile[] = [];
  const rejected: RejectedFile[] = [];
  const seen = new Set<string>();
  let total = 0;
  for (const { rawPath, file } of candidates) {
    const c = classifyDroppedPath(rawPath);
    if ('reason' in c) { rejected.push({ path: rawPath, reason: c.reason }); continue; }
    if (file.size > MAX_FILE_BYTES) { rejected.push({ path: rawPath, reason: 'fileTooLarge' }); continue; }
    if (accepted.length >= MAX_FILES) { rejected.push({ path: rawPath, reason: 'tooManyFiles' }); continue; }
    if (total + file.size > MAX_TOTAL_BYTES) { rejected.push({ path: rawPath, reason: 'totalTooLarge' }); continue; }
    if (seen.has(c.path.toLowerCase())) continue; // same file dropped twice
    seen.add(c.path.toLowerCase());
    total += file.size;
    accepted.push({ path: c.path, file, selected: true });
  }
  return { accepted, rejected };
}

// ---- Reading a drop (files AND folders) -------------------------------------------------

interface FsEntry {
  isFile: boolean; isDirectory: boolean; name: string; fullPath: string;
  file?: (_ok: (_f: File) => void, _err: (_e: unknown) => void) => void;
  createReader?: () => { readEntries: (_ok: (_e: FsEntry[]) => void, _err: (_e: unknown) => void) => void };
}

const readAll = (entry: FsEntry): Promise<FsEntry[]> =>
  new Promise((resolve, reject) => {
    const reader = entry.createReader!();
    const all: FsEntry[] = [];
    const next = () => reader.readEntries((batch) => {
      if (batch.length === 0) resolve(all); else { all.push(...batch); next(); }
    }, reject);
    next();
  });

/**
 * Whether a dropped DIRECTORY can hold anything the pack accepts. A whole `.minecraft` has
 * `saves/`, `versions/`, `logs/`... with thousands of files that would eat the file budget
 * before `mods/` is reached, so those are not even opened. The dropped folder itself may be a
 * wrapper (`MyPack/mods`), hence the one level of tolerance.
 */
export function shouldWalkDir(fullPath: string): boolean {
  const parts = fullPath.replace(/\\/g, '/').split('/').filter(Boolean);
  const isDir = (p: string) => (ALLOWED_DIRS as readonly string[]).includes(p);
  if (parts.length <= 1) return true;
  return isDir(parts[0]) || isDir(parts[1]);
}

async function walk(entry: FsEntry, out: { rawPath: string; file: File }[], budget: { left: number }): Promise<void> {
  if (budget.left <= 0) return;
  if (entry.isFile && entry.file) {
    const file = await new Promise<File>((ok, err) => entry.file!(ok, err));
    budget.left -= 1;
    out.push({ rawPath: entry.fullPath, file });
  } else if (entry.isDirectory && entry.createReader) {
    if (!shouldWalkDir(entry.fullPath)) return;
    for (const child of await readAll(entry)) await walk(child, out, budget);
  }
}

export interface CollectedDrop {
  /** A .zip / .mrpack dropped as before */
  archive: File | null;
  files: DroppedFile[];
  rejected: RejectedFile[];
}

export async function collectDropped(dt: DataTransfer): Promise<CollectedDrop> {
  // webkitGetAsEntry must run before the first await: the items are cleared afterwards
  const entries: FsEntry[] = [];
  const plain: File[] = [];
  for (const item of Array.from(dt.items ?? [])) {
    if (item.kind !== 'file') continue;
    const entry = (item as DataTransferItem & { webkitGetAsEntry?: () => FsEntry | null }).webkitGetAsEntry?.();
    if (entry) entries.push(entry); else { const f = item.getAsFile(); if (f) plain.push(f); }
  }
  if (entries.length === 0 && plain.length === 0) plain.push(...Array.from(dt.files));

  let archive: File | null = null;
  const candidates: { rawPath: string; file: File }[] = [];
  const budget = { left: MAX_FILES + 1 };
  const isArchive = (n: string) => /\.(zip|mrpack)$/i.test(n);
  for (const entry of entries) {
    if (entry.isFile && isArchive(entry.name)) {
      const f = await new Promise<File>((ok, err) => entry.file!(ok, err));
      archive ??= f;
    } else {
      await walk(entry, candidates, budget);
    }
  }
  for (const f of plain) {
    if (isArchive(f.name)) archive ??= f; else candidates.push({ rawPath: f.name, file: f });
  }
  const { accepted, rejected } = admit(candidates);
  return { archive, files: accepted, rejected };
}

// ---- Tree with checkboxes ---------------------------------------------------------------

export interface TreeNode {
  name: string;
  path: string;
  children: TreeNode[];
  /** Index in the files array, for leaves */
  fileIndex?: number;
}

export function buildTree(files: DroppedFile[]): TreeNode[] {
  const root: TreeNode = { name: '', path: '', children: [] };
  files.forEach((f, index) => {
    let node = root;
    const parts = f.path.split('/');
    parts.forEach((part, i) => {
      const path = parts.slice(0, i + 1).join('/');
      let child = node.children.find((c) => c.name === part);
      if (!child) { child = { name: part, path, children: [] }; node.children.push(child); }
      if (i === parts.length - 1) child.fileIndex = index;
      node = child;
    });
  });
  const sort = (n: TreeNode) => {
    n.children.sort((a, b) => Number(b.fileIndex === undefined) - Number(a.fileIndex === undefined) || a.name.localeCompare(b.name));
    n.children.forEach(sort);
  };
  sort(root);
  return root.children;
}

export function leafIndexes(node: TreeNode): number[] {
  return node.fileIndex !== undefined ? [node.fileIndex] : node.children.flatMap(leafIndexes);
}

/** 'all' | 'some' | 'none' for a folder or file row */
export function checkState(node: TreeNode, files: DroppedFile[]): 'all' | 'some' | 'none' {
  const leaves = leafIndexes(node);
  const on = leaves.filter((i) => files[i].selected).length;
  return on === 0 ? 'none' : on === leaves.length ? 'all' : 'some';
}

/** Adds the selected files to `zip` under `prefix` (`overrides/` for packs with a manifest, none for a plain zip) */
export async function addSelectedToZip(zip: JSZip, files: DroppedFile[], prefix: string): Promise<void> {
  for (const f of files) {
    if (!f.selected) continue;
    const safe = sanitizeRelPath(f.path);
    if (!safe) continue; // never trust a path twice
    zip.file(`${prefix}${safe}`, await f.file.arrayBuffer());
  }
}
