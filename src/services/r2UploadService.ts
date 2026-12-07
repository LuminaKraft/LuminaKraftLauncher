import { supabase } from './supabaseClient';
import { announceCatalogChange } from './catalogEvents';
import { UploadPartial, UploadUnconfirmed } from '../utils/publishVersion';

export interface OfficialModpackUpdate {
  expectedVersion: string;
  version: string;
  changelog: { en: string; es: string };
  recommendedRam?: number;
}

export class OfficialPublicationUnconfirmed extends Error {
  constructor() {
    super('Official modpack publication could not be confirmed');
  }
}

interface UploadProgress {
  loaded: number;
  total: number;
  percent: number;
}

/**
 * Direct upload to Cloudflare R2 bucket
 * Uses presigned URLs from the backend for secure, fast uploads
 */
export class R2UploadService {
  private static instance: R2UploadService;

  static getInstance(): R2UploadService {
    if (!this.instance) {
      this.instance = new R2UploadService();
    }
    return this.instance;
  }

  /**
   * Calculate SHA256 hash of a file
   * @param buffer - Exact bytes sent to R2
   * @returns SHA256 hash as hex string
   */
  private async calculateSha256(buffer: ArrayBuffer): Promise<string> {
    const hashBuffer = await crypto.subtle.digest('SHA-256', buffer);
    const hashArray = Array.from(new Uint8Array(hashBuffer));
    const hashHex = hashArray.map(b => b.toString(16).padStart(2, '0')).join('');
    return hashHex;
  }

  /**
   * Upload file directly to R2
   * @param file - File to upload
   * @param modpackId - Modpack ID
   * @param fileType - Type of file: 'modpack', 'logo', 'banner', 'screenshot'
   * @param onProgress - Progress callback
   * @param sortOrder - Sort order for screenshots (optional)
   * @param officialUpdate - Version details for transactionally updating an official ZIP
   * @returns Upload result with file URL
   */
  async uploadToR2(
    file: File,
    modpackId: string,
    fileType: 'modpack' | 'logo' | 'banner' | 'screenshot' = 'modpack',
    onProgress?: (_progress: UploadProgress) => void,
    sortOrder?: number,
    officialUpdate?: OfficialModpackUpdate,
    /** Called once the file is in storage, before it is registered, with its public URL */
    onStored?: (_publicUrl: string) => void
  ): Promise<{ fileUrl: string; fileSize: number; fileSha256?: string }> {
    try {

      // Get auth session
      const { data: { session } } = await supabase.auth.getSession();
      if (!session) {
        throw new Error('Not authenticated');
      }

      const fileBuffer = await file.arrayBuffer();
      const fileSha256 = fileType === 'modpack' ? await this.calculateSha256(fileBuffer) : undefined;

      // Step 1: Get presigned URL from backend
      const presignedUrlResponse = await fetch(`${import.meta.env.VITE_SUPABASE_URL}/functions/v1/get-r2-presigned-url`, {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${session.access_token}`,
          'Content-Type': 'application/json',
        },
        body: JSON.stringify({
          modpackId,
          filename: file.name,
          fileType,
          ...(officialUpdate && { officialUpdate, fileSize: file.size, fileSha256 }),
        }),
      });

      if (!presignedUrlResponse.ok) {
        const error = await presignedUrlResponse.json();
        throw new Error(error.error || 'Failed to get presigned URL');
      }

      const presigned = await presignedUrlResponse.json();
      const { url, signedHeaders, publicUrl, fileKey } = presigned;
      if (officialUpdate && presigned.officialUpdate !== true) {
        throw new Error('Backend does not support official release confirmation');
      }

      // Step 2: Upload file directly to R2 using signed headers

      // Report progress start
      if (onProgress) {
        onProgress({ loaded: 0, total: file.size, percent: 0 });
      }

      const uploadHeaders = new Headers(signedHeaders);
      if (!officialUpdate) uploadHeaders.set('Content-Type', file.type || 'application/octet-stream');
      const uploadResponse = await fetch(url, {
        method: 'PUT',
        headers: uploadHeaders,
        body: fileBuffer,
      });

      if (!uploadResponse.ok) {
        throw new Error(`R2 upload failed: ${uploadResponse.statusText}`);
      }


      onStored?.(publicUrl);

      // Report progress completion
      if (onProgress) {
        onProgress({ loaded: file.size, total: file.size, percent: 100 });
      }

      // Step 3: Register upload in database
      const registerBody: any = {
        modpackId,
        fileType,
        fileUrl: publicUrl,
        fileKey,
        fileSize: file.size,
        fileSha256,
        ...(officialUpdate && { officialUpdate }),
      };

      // Include sortOrder for screenshots
      if (fileType === 'screenshot' && sortOrder !== undefined) {
        registerBody.sortOrder = sortOrder;
      }

      // Step 4: Register upload in database with retry logic
      const registerUrl = `${import.meta.env.VITE_SUPABASE_URL}/functions/v1/register-modpack-upload`;

      async function hasCommittedRelease() {
        if (!officialUpdate) return false;
        try {
          const { data, error } = await supabase.from('modpack_versions')
            .select('file_path, file_url, file_sha256, file_size, changelog_i18n')
            .eq('modpack_id', modpackId).eq('version', officialUpdate.version).maybeSingle();
          const row = data as {
            file_path: string; file_url: string; file_sha256: string; file_size: number;
            changelog_i18n: { en?: string; es?: string } | null;
          } | null;
          return !error && row?.file_path === fileKey && row?.file_url === publicUrl &&
            row?.file_sha256 === fileSha256 && row?.file_size === file.size &&
            row?.changelog_i18n?.en === officialUpdate.changelog.en &&
            row?.changelog_i18n?.es === officialUpdate.changelog.es;
        } catch {
          return false;
        }
      }

      // What the catalog holds for this very file, asked when the answer does not settle it
      async function registered(): Promise<'yes' | 'no' | 'partial' | 'unknown'> {
        try {
          const table = (name: string) => (supabase as any).from(name);
          if (fileType === 'screenshot') {
            const { data, error } = await table('modpack_images')
              .select('id').eq('modpack_id', modpackId).eq('image_url', publicUrl).limit(1);
            return error ? 'unknown' : data?.length ? 'yes' : 'no';
          }
          if (fileType !== 'modpack') {
            const { data, error } = await table('modpacks').select(`${fileType}_url`).eq('id', modpackId).single();
            return error ? 'unknown' : data?.[`${fileType}_url`] === publicUrl ? 'yes' : 'no';
          }
          const version = await table('modpack_versions')
            .select('id').eq('modpack_id', modpackId).eq('file_url', publicUrl).limit(1);
          if (version.error) return 'unknown';
          if (!version.data?.length) return 'no';
          const pack = await table('modpacks').select('upload_status').eq('id', modpackId).single();
          return pack.error ? 'unknown' : pack.data?.upload_status === 'completed' ? 'yes' : 'partial';
        } catch {
          return 'unknown';
        }
      }

      let registerResponse: Response | null = null;
      // A request that got no real answer may still be running
      let ambiguous = false;
      let confirmed = false;
      const maxRetries = 2;

      for (let retryCount = 0; retryCount <= maxRetries; retryCount++) {
        try {
          if (retryCount > 0) {
            // Wait before retrying
            await new Promise(resolve => setTimeout(resolve, 1000 * retryCount));
          }

          // Create abort controller for timeout
          const controller = new AbortController();
          const timeoutId = setTimeout(() => controller.abort(), officialUpdate ? 120_000 : 30_000); // 30 second timeout

          try {
            registerResponse = await fetch(registerUrl, {
              method: 'POST',
              headers: {
                Authorization: `Bearer ${session.access_token}`,
                'Content-Type': 'application/json',
              },
              body: JSON.stringify(registerBody),
              signal: controller.signal,
            });
          } finally {
            clearTimeout(timeoutId);
          }

          if (!officialUpdate) {
            if (registerResponse.ok) {
              confirmed = true;
              break;
            }
            if (await registered() === 'yes') {
              confirmed = true;
              break;
            }
            if (registerResponse.status < 500) break;
            if (registerResponse.status > 500) ambiguous = true;
            // Registering a screenshot again would add it twice
            if (fileType === 'screenshot') break;
            continue;
          }
          if (registerResponse.ok) {
            const result = await registerResponse.json();
            if (result.success === true && typeof result.releaseId === 'string' &&
              result.version === officialUpdate.version) {
              confirmed = true;
              break;
            }
          }
          if (await hasCommittedRelease()) {
            confirmed = true;
            break;
          }
          if (registerResponse.status >= 400 && registerResponse.status < 500) break;
        } catch (error) {
          console.error(`❌ Attempt ${retryCount + 1} failed:`, error);

          if (officialUpdate && await hasCommittedRelease()) {
            confirmed = true;
            break;
          }
          if (!officialUpdate) {
            ambiguous = true;
            if (await registered() === 'yes') {
              confirmed = true;
              break;
            }
            if (fileType === 'screenshot') break;
          }
        }
      }

      if (officialUpdate && !confirmed &&
        (!registerResponse || registerResponse.ok || registerResponse.status >= 500)) {
        throw new OfficialPublicationUnconfirmed();
      }

      if (!officialUpdate && !confirmed) {
        const state = await registered();
        if (state === 'yes') confirmed = true;
        else if (state !== 'no') announceCatalogChange();
        if (state === 'partial') throw new UploadPartial();
        if (state === 'unknown' || (state === 'no' && ambiguous)) throw new UploadUnconfirmed();
      }

      if (!registerResponse && !confirmed) {
        throw new Error('Failed to get response from backend after retries');
      }
      // The edge function writes the catalog on the server: nothing else reports it
      if (confirmed || registerResponse?.ok) announceCatalogChange();

      if (!confirmed && registerResponse && !registerResponse.ok) {
        let errorMessage = 'Failed to register upload';
        try {
          const errorData = await registerResponse.json();
          errorMessage = errorData.error || errorData.details || errorMessage;
        } catch {
          errorMessage = `Server returned ${registerResponse.status}: ${registerResponse.statusText}`;
        }
        console.error('❌ Backend error response:', registerResponse.status, errorMessage);
        throw new Error(errorMessage);
      }


      return {
        fileUrl: publicUrl,
        fileSize: file.size,
        fileSha256,
      };
    } catch (error) {
      if (error instanceof UploadPartial || error instanceof UploadUnconfirmed) throw error;
      const errorMessage = error instanceof Error ? error.message : String(error);
      console.error('❌ Upload failed:', errorMessage);

      // Provide more specific error messages
      if (errorMessage.includes('Failed to fetch')) {
        throw new Error('Network error - Check your internet connection or try again later. If the problem persists, the backend server may be temporarily unavailable.');
      } else if (errorMessage.includes('timeout')) {
        throw new Error('Upload took too long to process - Try uploading a smaller file or check your connection');
      } else if (errorMessage.includes('Unauthorized') || errorMessage.includes('401')) {
        throw new Error('Authentication failed - Please login again');
      }

      throw error;
    }
  }
}

export default R2UploadService.getInstance();
