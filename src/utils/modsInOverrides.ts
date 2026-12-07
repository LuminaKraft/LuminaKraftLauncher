/** Names of the mods the pack already brings in its overrides, as a mod or a resource pack */
export function modsInOverrides(
  mods: Array<{ fileName: string }>,
  hasEntry: (_path: string) => boolean,
  folder = 'overrides',
): string[] {
  return mods
    .map((mod) => mod.fileName)
    .filter((name) => hasEntry(`${folder}/mods/${name}`) || hasEntry(`${folder}/resourcepacks/${name}`));
}
