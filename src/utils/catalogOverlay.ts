import type { Modpack } from '../types/launcher';

/**
 * An installed catalog modpack keeps a copy of its texts and images on disk. The
 * publisher can change them later (and the old image file is then deleted), so
 * what the live catalog says wins. Modpacks imported from a file are not in the
 * catalog and keep what the player set.
 */
export function overlayCatalog(local: Modpack, catalog: Modpack | undefined): Modpack {
  if (!catalog) return local;
  return {
    ...local,
    name: catalog.name || local.name,
    shortDescription: catalog.shortDescription || local.shortDescription,
    description: catalog.description || local.description,
    logo: catalog.logo || local.logo,
    backgroundImage: catalog.backgroundImage || local.backgroundImage,
    urlModpackZip: catalog.urlModpackZip || local.urlModpackZip,
    category: catalog.category || local.category,
  };
}
