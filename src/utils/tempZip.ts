/** Last part of a path as the file dialog returns it, with either kind of separator */
export function fileNameOf(path: string): string {
  return path.split(/[\\/]/).pop() || 'modpack.zip';
}

/** Name for the copy of a modpack ZIP that carries the files added by hand */
export function tempZipName(path: string, timestamp: number = Date.now()): string {
  return `luminakraft-modpack-${timestamp}-${fileNameOf(path)}`;
}
