import { supabase } from './supabaseClient';
import { announceCatalogChange } from './catalogEvents';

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
   * @param file - File to hash
   * @returns SHA256 hash as hex string
   */
  private async calculateSha256(file: File): Promise<string> {
    const buffer = await file.arrayBuffer();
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
   * @returns Upload result with file URL
   */
  async uploadToR2(
    file: File,
    modpackId: string,
    fileType: 'modpack' | 'logo' | 'banner' | 'screenshot' = 'modpack',
    onProgress?: (_progress: UploadProgress) => void,
    sortOrder?: number
  ): Promise<{ fileUrl: string; fileSize: number; fileSha256?: string }> {
    try {

      // Get auth session
      const { data: { session } } = await supabase.auth.getSession();
      if (!session) {
        throw new Error('Not authenticated');
      }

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
        }),
      });

      if (!presignedUrlResponse.ok) {
        const error = await presignedUrlResponse.json();
        throw new Error(error.error || 'Failed to get presigned URL');
      }

      const { url, signedHeaders, publicUrl, fileKey } = await presignedUrlResponse.json();

      // Step 2: Upload file directly to R2 using signed headers

      // Report progress start
      if (onProgress) {
        onProgress({ loaded: 0, total: file.size, percent: 0 });
      }

      const fileBuffer = await file.arrayBuffer();

      // Calculate SHA256 for modpack files (useful for integrity verification)
      let fileSha256: string | undefined;
      if (fileType === 'modpack') {
        fileSha256 = await this.calculateSha256(file);
      }

      const uploadResponse = await fetch(url, {
        method: 'PUT',
        headers: {
          ...signedHeaders,
          'Content-Type': file.type || 'application/octet-stream',
        },
        body: fileBuffer,
      });

      if (!uploadResponse.ok) {
        throw new Error(`R2 upload failed: ${uploadResponse.statusText}`);
      }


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
      };

      // Include sortOrder for screenshots
      if (fileType === 'screenshot' && sortOrder !== undefined) {
        registerBody.sortOrder = sortOrder;
      }

      // Step 4: Register upload in database with retry logic
      const registerUrl = `${import.meta.env.VITE_SUPABASE_URL}/functions/v1/register-modpack-upload`;

      let registerResponse: Response | null = null;
      const maxRetries = 2;

      for (let retryCount = 0; retryCount <= maxRetries; retryCount++) {
        try {
          if (retryCount > 0) {
            // Wait before retrying
            await new Promise(resolve => setTimeout(resolve, 1000 * retryCount));
          }

          // Create abort controller for timeout
          const controller = new AbortController();
          const timeoutId = setTimeout(() => controller.abort(), 30000); // 30 second timeout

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

          // If we get a response, break the retry loop
          break;
        } catch (error) {
          console.error(`❌ Attempt ${retryCount + 1} failed:`, error);

          // If this was the last retry, re-throw
          if (retryCount === maxRetries) {
            throw error;
          }
        }
      }

      if (!registerResponse) {
        throw new Error('Failed to get response from backend after retries');
      }
      // The edge function writes the catalog on the server: nothing else reports it
      if (registerResponse.ok) announceCatalogChange();

      if (!registerResponse.ok) {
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
