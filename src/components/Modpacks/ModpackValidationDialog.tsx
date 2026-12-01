import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { X, AlertTriangle, CheckCircle, ExternalLink, FileArchive, Package, Upload } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import { ModFileInfo } from '../../services/modpackValidationService';
import { Modal } from '../Common/Modal';
import { Button } from '../Common/Button';

interface ModpackValidationDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onContinue: (_uploadedFiles?: Map<string, File>) => void;
  modpackName: string;
  modsWithoutUrl: ModFileInfo[];
  modsInOverrides: string[];
}

export const ModpackValidationDialog: React.FC<ModpackValidationDialogProps> = ({
  isOpen,
  onClose,
  onContinue,
  modpackName,
  modsWithoutUrl,
  modsInOverrides
}) => {
  const { t } = useTranslation();
  const [uploadedFiles, setUploadedFiles] = useState<Map<string, File>>(new Map());
  const [isDragging, setIsDragging] = useState(false);

  const missingMods = modsWithoutUrl.filter(
    mod => !modsInOverrides.includes(mod.fileName)
  );

  const canContinue = missingMods.length === 0 || missingMods.every(mod => uploadedFiles.has(mod.fileName));

  const handleOpenUrl = async (url: string) => {
    try {
      // Try using Tauri API to open external URLs
      await invoke('open_url', { url });
    } catch (error) {
      // Fallback to regular window.open for web environment
      console.warn('Tauri command not available, using fallback:', error);
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  };

  /**
   * Calculate SHA1 hash of a file using WebCrypto API
   */
  const calculateSHA1 = async (file: File): Promise<string> => {
    const buffer = await file.arrayBuffer();
    const hashBuffer = await crypto.subtle.digest('SHA-1', buffer);
    const hashArray = Array.from(new Uint8Array(hashBuffer));
    return hashArray.map(b => b.toString(16).padStart(2, '0')).join('');
  };

  /**
   * Get expected SHA1 hash from mod info
   */
  const getExpectedSHA1 = (mod: ModFileInfo): string | null => {
    if (!mod.hashes) return null;
    const sha1Hash = mod.hashes.find(h => h.algo === 1); // 1 = SHA1
    return sha1Hash?.value?.toLowerCase() || null;
  };

  const handleFileUpload = async (mod: ModFileInfo, file: File) => {
    // Validate it's a JAR or ZIP file
    if (!file.name.endsWith('.jar') && !file.name.endsWith('.zip')) {
      toast.error(t('publishModpack.validation.invalidFileType'));
      return;
    }

    // Get expected SHA1 hash from CurseForge data
    const expectedHash = getExpectedSHA1(mod);

    if (expectedHash) {
      // Calculate SHA1 of uploaded file
      const loadingToast = toast.loading(t('publishModpack.validation.verifyingHash'));
      try {
        const actualHash = await calculateSHA1(file);
        toast.dismiss(loadingToast);

        if (actualHash.toLowerCase() !== expectedHash.toLowerCase()) {
          toast.error(t('publishModpack.validation.hashMismatch'));
          return;
        }
      } catch (error) {
        toast.dismiss(loadingToast);
        console.error('Error calculating hash:', error);
        // Fallback to size check if hash calculation fails
        if (mod.fileLength && mod.fileLength > 0 && file.size !== mod.fileLength) {
          toast.error(t('publishModpack.validation.fileSizeMismatch', {
            expected: (mod.fileLength / 1024).toFixed(1),
            got: (file.size / 1024).toFixed(1)
          }));
          return;
        }
      }
    } else if (mod.fileLength && mod.fileLength > 0) {
      // Fallback to size check if no hash available
      if (file.size !== mod.fileLength) {
        toast.error(t('publishModpack.validation.fileSizeMismatch', {
          expected: (mod.fileLength / 1024).toFixed(1),
          got: (file.size / 1024).toFixed(1)
        }));
        return;
      }
    }

    const newFiles = new Map(uploadedFiles);
    newFiles.set(mod.fileName, file);
    setUploadedFiles(newFiles);
  };

  const handleBulkFileUpload = async (files: FileList | File[]) => {
    const fileArray = Array.from(files);
    const validFiles = fileArray.filter(f => f.name.endsWith('.jar') || f.name.endsWith('.zip'));

    if (validFiles.length === 0) {
      toast.error(t('publishModpack.validation.noValidFiles'));
      return;
    }

    const loadingToast = toast.loading(t('publishModpack.validation.verifyingFiles', { count: validFiles.length }));

    const newFiles = new Map(uploadedFiles);
    let matchedCount = 0;
    let verificationFailedCount = 0;

    // Try to match each file with a missing mod by hash first, then by size
    for (const file of validFiles) {
      let matchingMod: ModFileInfo | undefined;

      // Priority 1: Match by SHA1 hash (100% accurate)
      const fileHash = await calculateSHA1(file).catch(() => null);
      if (fileHash) {
        matchingMod = missingMods.find(mod => {
          const expectedHash = getExpectedSHA1(mod);
          return expectedHash && expectedHash.toLowerCase() === fileHash.toLowerCase();
        });
      }

      // Priority 2: Match by exact file size (fallback if no hash match)
      if (!matchingMod) {
        matchingMod = missingMods.find(mod =>
          mod.fileLength && mod.fileLength > 0 && file.size === mod.fileLength
        );
      }

      if (matchingMod && !newFiles.has(matchingMod.fileName)) {
        newFiles.set(matchingMod.fileName, file);
        matchedCount++;
      } else {
        // File didn't match any mod's hash/size = verification failed
        verificationFailedCount++;
      }
    }

    toast.dismiss(loadingToast);
    setUploadedFiles(newFiles);

    if (matchedCount > 0) {
      toast.success(t('publishModpack.validation.filesMatched', { count: matchedCount }));
    }
    if (verificationFailedCount > 0) {
      toast.error(t('publishModpack.validation.filesVerificationFailed', { count: verificationFailedCount }));
    }
  };

  const handleRemoveFile = (fileName: string) => {
    const newFiles = new Map(uploadedFiles);
    newFiles.delete(fileName);
    setUploadedFiles(newFiles);
  };

  const handleDragOver = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(true);
  };

  const handleDragLeave = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);

    const files = e.dataTransfer.files;
    if (files.length > 0) {
      handleBulkFileUpload(files);
    }
  };

  return (
    <Modal
      open={isOpen}
      onClose={onClose}
      dismiss="none"
      title={t('publishModpack.validation.title')}
      size="lg"
      footer={
        <>
          <Button type="button" variant="secondary" onClick={onClose}>
            {t('publishModpack.validation.buttons.cancel')}
          </Button>
          <Button
            type="button"
            onClick={() => onContinue(uploadedFiles.size > 0 ? uploadedFiles : undefined)}
            disabled={!canContinue}
          >
            {canContinue ? (uploadedFiles.size > 0 ? t('publishModpack.validation.buttons.continueWithFiles', { count: uploadedFiles.size }) : t('publishModpack.validation.buttons.continue')) : t('publishModpack.validation.buttons.cannotImportYet')}
          </Button>
        </>
      }
    >
        <div>
          <p className="mb-4 flex items-center gap-2 text-sm text-fg-secondary">
            <Package className="w-4 h-4 text-accent" aria-hidden="true" />
            {modpackName}
          </p>
          {/* Mods with empty URL */}
          {modsWithoutUrl.length > 0 && (
            <div className="mb-6">
              <h4 className="font-semibold text-fg mb-4 flex items-center gap-2">
                <FileArchive className="w-4 h-4" />
                {missingMods.length > 0
                  ? t('publishModpack.validation.fileMissing', { count: missingMods.length })
                  : t('publishModpack.validation.allFilesPresent', { count: modsWithoutUrl.length })
                }
              </h4>

              {/* Bulk Upload / Drag & Drop Zone */}
              {missingMods.length > 0 && (
                <div
                  onDragOver={handleDragOver}
                  onDragLeave={handleDragLeave}
                  onDrop={handleDrop}
                  className={`mb-4 border-2 border-dashed rounded-lg p-4 text-center transition-all ${isDragging
                    ? 'border-lumina-500 bg-lumina-500/10'
                    : 'border-line-strong hover:border-lumina-500/60'
                    }`}
                >
                  <div className="flex flex-col items-center gap-2">
                    <Upload className="w-8 h-8 text-fg-muted" aria-hidden="true" />
                    <p className="text-sm font-medium text-fg">
                      {t('publishModpack.validation.dragAndDrop')}
                    </p>
                    <p className="text-xs text-fg-secondary">
                      {t('publishModpack.validation.autoMatched')} ({t('publishModpack.validation.remaining', { count: missingMods.length - uploadedFiles.size })})
                    </p>
                    <label className="mt-2 px-4 py-2 bg-primary hover:bg-primary-hover text-fg text-sm rounded-lg transition-colors cursor-pointer focus-within:outline focus-within:outline-2 focus-within:outline-focus">
                      {t('publishModpack.validation.selectMultiple')}
                      <input
                        type="file"
                        multiple
                        accept=".jar,.zip"
                        className="hidden"
                        onChange={(e) => {
                          if (e.target.files) {
                            handleBulkFileUpload(e.target.files);
                            e.target.value = ''; // Reset input
                          }
                        }}
                      />
                    </label>
                  </div>
                </div>
              )}

              <div className="space-y-2 max-h-60 overflow-y-auto">
                {modsWithoutUrl.map((mod, index) => {
                  const isInOverrides = modsInOverrides.includes(mod.fileName);
                  const uploadedFile = uploadedFiles.get(mod.fileName);
                  const isResolved = isInOverrides || uploadedFile !== undefined;
                  const curseforgeUrl = mod.modWebsiteUrl
                    ? `${mod.modWebsiteUrl}/files/${mod.id}`
                    : `https://www.curseforge.com/minecraft/mc-mods/search?search=${encodeURIComponent(mod.fileName)}`;

                  return (
                    <div
                      key={index}
                      className={`p-3 rounded-lg border ${isResolved
                        ? 'bg-success-solid/10 border-success-solid/30'
                        : 'bg-danger-solid/10 border-danger-solid/30'
                        }`}
                    >
                      <div className="flex items-center justify-between gap-3">
                        <div className="flex items-center gap-2 flex-1 min-w-0">
                          {isResolved ? (
                            <CheckCircle className="w-4 h-4 text-success flex-shrink-0" />
                          ) : (
                            <AlertTriangle className="w-4 h-4 text-danger flex-shrink-0" />
                          )}
                          <div className="flex-1 min-w-0">
                            <p className="text-sm font-medium text-fg truncate">
                              {mod.displayName || mod.fileName}
                            </p>
                            {isResolved && (
                              <p className="text-xs text-fg-secondary">
                                {isInOverrides
                                  ? t('publishModpack.validation.inOverrides')
                                  : t('publishModpack.validation.uploadFile')}
                              </p>
                            )}
                          </div>
                        </div>
                        <div className="flex gap-2 flex-shrink-0">
                          {!isInOverrides && !uploadedFile && (
                            <>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  handleOpenUrl(curseforgeUrl);
                                }}
                                className="flex items-center gap-1 px-2 py-1 text-xs bg-primary hover:bg-primary-hover text-fg rounded transition-colors"
                              >
                                <ExternalLink className="w-3 h-3" />
                                {t('publishModpack.validation.downloadButton')}
                              </button>
                              <label className="flex items-center gap-1 px-2 py-1 text-xs bg-success-solid hover:brightness-110 text-fg rounded transition-colors cursor-pointer focus-within:outline focus-within:outline-2 focus-within:outline-focus">
                                <Upload className="w-3 h-3" />
                                {t('publishModpack.validation.uploadButton')}
                                <input
                                  type="file"
                                  accept=".jar,.zip"
                                  className="hidden"
                                  onChange={(e) => {
                                    const file = e.target.files?.[0];
                                    if (file) {
                                      handleFileUpload(mod, file);
                                      e.target.value = ''; // Reset input
                                    }
                                  }}
                                />
                              </label>
                            </>
                          )}
                          {uploadedFile && (
                            <button
                              type="button"
                              onClick={() => handleRemoveFile(mod.fileName)}
                              className="flex items-center gap-1 px-2 py-1 text-xs bg-danger-solid hover:bg-danger-solid-hover text-fg rounded transition-colors"
                            >
                              <X className="w-3 h-3" />
                              {t('publishModpack.validation.removeFile')}
                            </button>
                          )}
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

        </div>
    </Modal>
  );
};

export default ModpackValidationDialog;
