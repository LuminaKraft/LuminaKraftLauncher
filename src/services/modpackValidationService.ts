import { supabase } from './supabaseClient';
import { readModpackManifest } from '../utils/importedModpack';
import { modsInOverrides } from '../utils/modsInOverrides';

export interface ModpackManifest {
  name: string;
  version: string;
  minecraft: {
    version: string;
    modLoaders: Array<{ id: string; primary: boolean }>;
  };
  files: Array<{
    projectID: number;
    fileID: number;
    required: boolean;
  }>;
}

export interface ModFileInfo {
  id: number;
  modId: number;
  displayName: string;
  fileName: string;
  downloadUrl: string | null;
  fileStatus: number;
  fileLength: number; // File size in bytes for validation
  hashes?: Array<{ algo: number; value: string }>; // 1=SHA1, 2=MD5
  isAvailable: boolean;
  modSlug?: string;
  modWebsiteUrl?: string;
}

export interface ValidationResult {
  success: boolean;
  isPlain?: boolean;
  manifest?: ModpackManifest;
  modsWithoutUrl: ModFileInfo[];
  modsInOverrides: string[];
  error?: string;
}

type ReferencedFiles = { files?: Array<{ fileID: number; required?: boolean }> };

function assertRequiredResolved(manifest: ReferencedFiles | undefined, found: Array<{ id: number }>): void {
  const known = new Set(found.map(file => file.id));
  const missing = (manifest?.files ?? []).filter(file => file.required !== false && !known.has(file.fileID));
  if (missing.length > 0) {
    throw new Error(`UNVERIFIED_REFERENCES: required files not found: ${missing.map(file => file.fileID).join(', ')}`);
  }
}

/** An optional file without a download link must not block publishing */
function withoutOptional<T extends { id: number }>(mods: T[], manifest: ReferencedFiles | undefined): T[] {
  const optional = new Set((manifest?.files ?? []).filter(file => file.required === false).map(file => file.fileID));
  return mods.filter(mod => !optional.has(mod.id));
}

class ModpackValidationService {
  private static instance: ModpackValidationService;

  static getInstance(): ModpackValidationService {
    if (!ModpackValidationService.instance) {
      ModpackValidationService.instance = new ModpackValidationService();
    }
    return ModpackValidationService.instance;
  }

  /**
   * Validate a modpack ZIP from a file path (for Tauri native file dialog)
   * Rust reads the manifest and the override names from the ZIP's index, so the
   * file is never loaded into the page
   */
  async validateModpackZipFromPath(filePath: string): Promise<ValidationResult> {
    try {
      const { manifest, isModrinth, overrideFiles } = await readModpackManifest(filePath);

      // Modrinth manifests carry direct download URLs: nothing else to check
      if (isModrinth) {
        return {
          success: true,
          manifest: {
            name: manifest.name,
            version: manifest.versionId || '1.0.0',
            minecraft: { version: manifest.dependencies?.minecraft || '1.20.1', modLoaders: [] },
            files: []
          },
          modsWithoutUrl: [],
          modsInOverrides: []
        };
      }

      const fileIds = (manifest as ModpackManifest).files.map(f => f.fileID);
      const modsInfo = await this.fetchModsInfo(fileIds);
      assertRequiredResolved(manifest as ModpackManifest, modsInfo);
      const modsWithoutUrl = withoutOptional(modsInfo.filter(mod => !mod.downloadUrl), manifest as ModpackManifest);
      const entries = new Set(overrideFiles);

      return {
        success: true,
        manifest,
        modsWithoutUrl,
        modsInOverrides: modsInOverrides(modsWithoutUrl, path => entries.has(path))
      };
    } catch (error) {
      console.error('Error validating modpack from path:', error);
      return {
        success: false,
        modsWithoutUrl: [],
        modsInOverrides: [],
        // Tauri rejects with the backend's text, not with an Error
        error: error instanceof Error ? error.message : String(error)
      };
    }
  }

  /**
   * Validate a modpack ZIP file using Web Worker for non-blocking processing
   * - Parses manifest.json
   * - Checks which mods have empty downloadUrl
   * - Verifies if those mods are in overrides/mods/
   */
  async validateModpackZip(file: File): Promise<ValidationResult> {
    try {
      // Phase 1: Use Web Worker to extract file IDs without blocking UI
      const phase1Result = await this.workerGetFileIds(file);

      if (phase1Result.success && phase1Result.isPlain) {
        return { success: true, isPlain: true, modsWithoutUrl: [], modsInOverrides: [] };
      }

      if (!phase1Result.success || !phase1Result.fileIds) {
        return {
          success: false,
          modsWithoutUrl: [],
          modsInOverrides: [],
          error: phase1Result.error || 'Failed to extract manifest from ZIP'
        };
      }

      // Phase 2: Query Supabase Edge Function to get mod file info (async, non-blocking)
      const modsInfo = await this.fetchModsInfo(phase1Result.fileIds);

      assertRequiredResolved(phase1Result.manifest, modsInfo);

      // Phase 3: Use Web Worker again to check overrides with mod info
      const phase3Result = await this.workerValidateOverrides(file, modsInfo);

      return {
        success: phase3Result.success,
        manifest: phase3Result.manifest || phase1Result.manifest,
        modsWithoutUrl: withoutOptional(phase3Result.modsWithoutUrl, phase1Result.manifest),
        modsInOverrides: phase3Result.modsInOverrides,
        error: phase3Result.error
      };
    } catch (error) {
      console.error('Error validating modpack:', error);
      return {
        success: false,
        modsWithoutUrl: [],
        modsInOverrides: [],
        error: error instanceof Error ? error.message : 'Unknown error'
      };
    }
  }

  /**
   * Use Web Worker to extract file IDs from manifest without blocking UI
   */
  private workerGetFileIds(file: File): Promise<ValidationResult & { fileIds?: number[] }> {
    return new Promise((resolve, reject) => {
      try {
        const worker = new Worker(
          new URL('../workers/modpackValidationWorker.ts', import.meta.url),
          { type: 'module' }
        );

        const timeout = setTimeout(() => {
          worker.terminate();
          reject(new Error('Timeout extracting manifest from ZIP'));
        }, 30000);

        worker.onmessage = (event: MessageEvent<ValidationResult & { fileIds?: number[] }>) => {
          clearTimeout(timeout);
          worker.terminate();
          resolve(event.data);
        };

        worker.onerror = (error: ErrorEvent) => {
          clearTimeout(timeout);
          worker.terminate();
          reject(error);
        };

        worker.postMessage({
          file,
          getFileIds: true
        });
      } catch (error) {
        reject(error);
      }
    });
  }

  /**
   * Use Web Worker to validate overrides without blocking UI
   */
  private workerValidateOverrides(file: File, modsInfo: ModFileInfo[]): Promise<ValidationResult> {
    return new Promise((resolve, reject) => {
      try {
        const worker = new Worker(
          new URL('../workers/modpackValidationWorker.ts', import.meta.url),
          { type: 'module' }
        );

        const timeout = setTimeout(() => {
          worker.terminate();
          reject(new Error('Timeout validating ZIP overrides'));
        }, 60000);

        worker.onmessage = (event: MessageEvent<ValidationResult>) => {
          clearTimeout(timeout);
          worker.terminate();
          resolve(event.data);
        };

        worker.onerror = (error: ErrorEvent) => {
          clearTimeout(timeout);
          worker.terminate();
          reject(error);
        };

        worker.postMessage({
          file,
          modsInfo,
          getFileIds: false
        });
      } catch (error) {
        reject(error);
      }
    });
  }

  /**
   * Fetch mod file information from CurseForge via Supabase Edge Function
   */
  private async fetchModsInfo(fileIds: number[]): Promise<ModFileInfo[]> {
    const BATCH_SIZE = 50;
    const allModFiles: ModFileInfo[] = [];

    // Step 1: Fetch file information
    for (let i = 0; i < fileIds.length; i += BATCH_SIZE) {
      const batch = fileIds.slice(i, i + BATCH_SIZE);

      try {
        const { data, error } = await supabase.functions.invoke('curseforge-proxy', {
          body: {
            endpoint: '/mods/files',
            method: 'POST',
            body: {
              fileIds: batch
            }
          }
        });

        if (error || !Array.isArray(data?.data)) {
          throw error ?? new Error('Empty answer');
        }
        allModFiles.push(...data.data);
      } catch (error) {
        console.error('Error in batch fetch:', error);
        // Going on would validate a pack without knowing what part of it is
        throw new Error('UNVERIFIED_REFERENCES: could not check the CurseForge references');
      }
    }

    // Step 2: Get unique mod IDs and fetch mod information
    const uniqueModIds = [...new Set(allModFiles.map(file => file.modId))];
    const modInfoMap = new Map<number, { slug: string; websiteUrl: string }>();

    for (let i = 0; i < uniqueModIds.length; i += BATCH_SIZE) {
      const batch = uniqueModIds.slice(i, i + BATCH_SIZE);

      try {
        const { data, error } = await supabase.functions.invoke('curseforge-proxy', {
          body: {
            endpoint: '/mods',
            method: 'POST',
            body: {
              modIds: batch
            }
          }
        });

        if (error) {
          console.error('Error fetching mod info:', error);
          continue;
        }

        if (data?.data) {
          for (const mod of data.data) {
            modInfoMap.set(mod.id, {
              slug: mod.slug,
              websiteUrl: mod.links?.websiteUrl || ''
            });
          }
        }
      } catch (error) {
        console.error('Error fetching mod info:', error);
      }
    }

    // Step 3: Enrich file info with mod info
    return allModFiles.map(file => {
      const modInfo = modInfoMap.get(file.modId);
      return {
        ...file,
        modSlug: modInfo?.slug,
        modWebsiteUrl: modInfo?.websiteUrl
      };
    });
  }

  /**
   * Get user-friendly file status text
   */
  getFileStatusText(status: number): string {
    const statusMap: Record<number, string> = {
      1: 'Processing',
      2: 'Changes Required',
      3: 'Under Review',
      4: 'Approved',
      5: 'Rejected',
      6: 'Malware Detected',
      7: 'Deleted',
      8: 'Archived',
      9: 'Testing',
      10: 'Released',
      11: 'Ready For Review',
      12: 'Deprecated',
      13: 'Baking',
      14: 'Awaiting Publishing',
      15: 'Failed Publishing'
    };

    return statusMap[status] || 'Unknown';
  }
}

export default ModpackValidationService;
