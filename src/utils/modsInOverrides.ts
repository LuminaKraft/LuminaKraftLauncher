/** Names of the mods the pack already brings in its overrides, as a mod or a resource pack */
export function modsInOverrides(mods: Array<{ fileName: string }>, hasEntry: (_path: string) => boolean): string[] {
  return mods
    .map((mod) => mod.fileName)
    .filter((name) => hasEntry(`overrides/mods/${name}`) || hasEntry(`overrides/resourcepacks/${name}`));
}
