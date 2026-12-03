import { invoke } from '@tauri-apps/api/core';
import { appDataDir, join } from '@tauri-apps/api/path';
import { mkdir, remove, writeFile } from '@tauri-apps/plugin-fs';
import { tempZipName } from './tempZip';

const CHUNK_BYTES = 4 * 1024 * 1024;

interface OverridesZipRequest {
  /** Path of the modpack ZIP on disk, or the file the page holds (copied to disk first) */
  original: string | File;
  addedFiles: Iterable<File>;
  /** Where to write the result; by default a new file in the app's temp folder */
  outputPath?: string;
  /** Fraction (0 to 1) of the page's files already copied to disk */
  onCopyProgress?: (_fraction: number) => void;
}

/** Writes a File to disk a chunk at a time, so it is never whole in memory */
async function copyToDisk(file: File, path: string, onChunk: (_bytes: number) => void): Promise<void> {
  let offset = 0;
  do {
    const chunk = new Uint8Array(await file.slice(offset, offset + CHUNK_BYTES).arrayBuffer());
    await writeFile(path, chunk, { append: offset > 0 });
    offset += CHUNK_BYTES;
    onChunk(chunk.byteLength);
  } while (offset < file.size);
}

/**
 * Builds a copy of a modpack ZIP with files added to its overrides. Rust does the ZIP work
 * from disk; the page only copies the files it holds into the app's temp folder.
 * Returns the path of the new ZIP.
 */
export async function createZipWithOverrides({ original, addedFiles, outputPath, onCopyProgress }: OverridesZipRequest): Promise<string> {
  const tempDir = await join(await appDataDir(), 'temp');
  const stagingDir = await join(tempDir, `overrides-${crypto.randomUUID()}`);
  const files = Array.from(addedFiles);
  const toCopy = typeof original === 'string' ? files : [original, ...files];
  const totalBytes = toCopy.reduce((sum, file) => sum + file.size, 0);
  let copiedBytes = 0;
  const onChunk = (bytes: number) => {
    copiedBytes += bytes;
    if (totalBytes > 0) onCopyProgress?.(copiedBytes / totalBytes);
  };

  await mkdir(stagingDir, { recursive: true });
  try {
    let originalPath: string;
    if (typeof original === 'string') {
      originalPath = original;
    } else {
      originalPath = await join(stagingDir, 'original.zip');
      await copyToDisk(original, originalPath, onChunk);
    }

    // A folder of their own, so no added file can collide with the copy of the original
    const filesDir = await join(stagingDir, 'files');
    await mkdir(filesDir, { recursive: true });
    const addedFilePaths: string[] = [];
    for (const file of files) {
      const path = await join(filesDir, file.name);
      await copyToDisk(file, path, onChunk);
      addedFilePaths.push(path);
    }

    const outputZipPath = outputPath
      ?? await join(tempDir, tempZipName(typeof original === 'string' ? original : original.name));
    await invoke('create_modpack_with_overrides', { originalZipPath: originalPath, addedFilePaths, outputZipPath });
    return outputZipPath;
  } finally {
    await remove(stagingDir, { recursive: true }).catch((error) => {
      console.warn(`[Cleanup] Failed to delete ${stagingDir}:`, error);
    });
  }
}
