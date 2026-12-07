import React, { useState, useRef, useEffect } from 'react';
import { createPortal } from 'react-dom';
import toast from 'react-hot-toast';
import { useTranslation } from 'react-i18next';
import i18n from '../../i18n';
import { FormField } from '../Common/FormField';
import { Plus, X, Upload, FileArchive, RefreshCw, Check, ChevronRight, ChevronLeft, Info, Image as ImageIcon, FileText, Package, Layers, ChevronDown, ChevronUp, Settings, AlertCircle, Globe, Shield, ShieldOff } from 'lucide-react';
import { save } from '@tauri-apps/plugin-dialog';
import { listen } from '@tauri-apps/api/event';
import { createZipWithOverrides } from '../../utils/modpackOverridesZip';
import JSZip from 'jszip';
import { prepareModpackZip } from '../../utils/modpackPackage';
import { clearDraft, inputsKey, resolveDraft, storedDraft, saveDraft } from '../../utils/publishDraft';
import { UploadUnconfirmed } from '../../utils/publishVersion';
import PathAutocompleteInput from '../Common/PathAutocompleteInput';
import { extractZipInstancePaths, COMMON_INSTANCE_PATHS } from '../../utils/modpackZipPaths';
import { supabase } from '../../services/supabaseClient';
import ModpackManagementService from '../../services/modpackManagementService';
import R2UploadService, { OfficialPublicationUnconfirmed } from '../../services/r2UploadService';
import { useModpackValidation } from '../../hooks/useModpackValidation';
import { ModpackValidationDialog } from './ModpackValidationDialog';
import { LegacyConfirmDialog as ConfirmDialog } from '../Common/ConfirmDialog';
import AuthService from '../../services/authService';
import type { DiscordAccount } from '../../types/launcher';
import { PublishStepper } from './Publish/PublishStepper';
import { PublishPreviewCard } from './Publish/PublishPreviewCard';
import { classifyProtectedPath, normalizeProtectedPath } from '../../utils/protectedPaths';
import { collectDropped, addSelectedToZip, type DroppedFile } from '../../utils/droppedFiles';
import DroppedFilesPanel, { type ScanMap } from './DroppedFilesPanel';

interface Feature {
  title: { en: string; es: string };
  description: { en: string; es: string };
  icon: string;
}

interface FormData {
  name: { en: string; es: string };
  shortDescription: { en: string; es: string };
  description: { en: string; es: string };
  version: string;
  minecraftVersion: string;
  modloader: 'forge' | 'fabric' | 'neoforge' | 'quilt';
  modloaderVersion: string;
  recommendedRam?: number;
  gamemode?: string;
  serverIp?: string;
  primaryColor: string;
  features: Feature[];
  category?: 'official' | 'partner' | 'community';
  isComingSoon?: boolean;
  allowCustomMods?: boolean;
  allowCustomResourcepacks?: boolean;
  customProtectedPaths?: string[];
}

interface PublishModpackFormProps {
  onNavigate?: (_section: string) => void;
}

export function PublishModpackForm({ onNavigate }: PublishModpackFormProps) {
  const { t } = useTranslation();
  const service = ModpackManagementService.getInstance();
  const authService = AuthService.getInstance();

  const [discordAccount, setDiscordAccount] = useState<DiscordAccount | null>(null);
  const [isCheckingAccess, setIsCheckingAccess] = useState(true);
  const [isLinkingDiscord, setIsLinkingDiscord] = useState(false);
  const [userRole, setUserRole] = useState<'admin' | 'partner' | 'user' | null>(null);
  const [partnerName, setPartnerName] = useState<string | null>(null);

  // Load saved form data from localStorage
  const getSavedFormData = (): FormData => {
    try {
      const saved = localStorage.getItem('publishModpackFormData');
      if (saved) {
        return JSON.parse(saved);
      }
    } catch (e) {
      console.warn('Failed to load saved form data:', e);
    }
    return {
      name: { en: '', es: '' },
      shortDescription: { en: '', es: '' },
      description: { en: '', es: '' },
      version: '1.0.0',
      minecraftVersion: '1.20.1',
      modloader: 'forge',
      modloaderVersion: '47.2.0',
      primaryColor: '#3b82f6',
      features: [],
      isComingSoon: false,
      allowCustomMods: true,
      allowCustomResourcepacks: true,
      customProtectedPaths: [],
    };
  };

  const getSavedStep = (): number => {
    try {
      const saved = localStorage.getItem('publishModpackFormStep');
      if (saved) {
        return parseInt(saved, 10) || 1;
      }
    } catch (e) {
      console.warn('Failed to load saved step:', e);
    }
    return 1;
  };

  // Get user's current i18n language as the default
  const getUserLang = (): 'en' | 'es' => {
    const lang = i18n.language;
    return lang === 'es' ? 'es' : 'en';
  };

  const [formData, setFormData] = useState<FormData>(getSavedFormData);

  const [zipFile, setZipFile] = useState<File | null>(null);
  const [zipPaths, setZipPaths] = useState<string[]>([]);
  const [logoFile, setLogoFile] = useState<File | null>(null);
  const [bannerFile, setBannerFile] = useState<File | null>(null);
  const [screenshotFiles, setScreenshotFiles] = useState<File[]>([]);
  const [uploadProgress, setUploadProgress] = useState(0);
  const [isUploading, setIsUploading] = useState(false);
  const [isDragging, setIsDragging] = useState(false);
  const [isDraggingLogo, setIsDraggingLogo] = useState(false);
  const [isDraggingBanner, setIsDraggingBanner] = useState(false);
  const [isDraggingScreenshots, setIsDraggingScreenshots] = useState(false);
  const [currentLang, setCurrentLang] = useState<'en' | 'es'>(getUserLang);
  const [currentStep, setCurrentStep] = useState(getSavedStep);
  const [nameError, setNameError] = useState<string | null>(null);
  const [isCheckingName, setIsCheckingName] = useState(false);
  const [showAdvancedProtection, setShowAdvancedProtection] = useState(false);
  const [topProtectionMode, setTopProtectionMode] = useState<'protected' | 'open'>(() =>
    formData.allowCustomMods && formData.allowCustomResourcepacks ? 'open' : 'protected'
  );
  const fileInputRef = useRef<HTMLInputElement>(null);
  // These labels sit above a drop zone, so FormField cannot wrap their file input
  const logoInputId = React.useId();
  const bannerInputId = React.useId();
  const screenshotsInputId = React.useId();

  // Save form data to localStorage whenever it changes
  useEffect(() => {
    try {
      localStorage.setItem('publishModpackFormData', JSON.stringify(formData));
    } catch (e) {
      console.warn('Failed to save form data:', e);
    }
  }, [formData]);

  // Save current step to localStorage
  useEffect(() => {
    try {
      localStorage.setItem('publishModpackFormStep', currentStep.toString());
    } catch (e) {
      console.warn('Failed to save step:', e);
    }
  }, [currentStep]);

  // Reset language to user's language when step changes
  useEffect(() => {
    setCurrentLang(getUserLang());
  }, [currentStep]);

  const getSteps = () => [
    { id: 1, title: t('publishModpack.steps.upload'), icon: Upload, description: t('publishModpack.steps.uploadDesc') },
    { id: 2, title: t('publishModpack.steps.basicInfo'), icon: Package, description: t('publishModpack.steps.basicInfoDesc') },
    { id: 3, title: t('publishModpack.steps.details'), icon: FileText, description: t('publishModpack.steps.detailsDesc') },
    { id: 4, title: t('publishModpack.steps.media'), icon: ImageIcon, description: t('publishModpack.steps.mediaDesc') },
    { id: 5, title: t('publishModpack.steps.review'), icon: Check, description: t('publishModpack.steps.reviewDesc') }
  ];

  // Helper to render language tabs with user's language first
  const userLang = getUserLang();
  const languageOrder: Array<'en' | 'es'> = userLang === 'es' ? ['es', 'en'] : ['en', 'es'];
  const langLabels = {
    en: t('publishModpack.language.english'),
    es: t('publishModpack.language.spanish')
  };

  const renderLanguageTabs = () => (
    <div className="flex gap-2 mb-6 border-b border-line">
      {languageOrder.map((lang) => (
        <button
          key={lang}
          type="button"
          onClick={() => setCurrentLang(lang)}
          className={`px-4 py-2 font-medium transition-colors relative ${currentLang === lang
            ? 'text-accent'
            : 'text-fg-muted hover:text-fg-secondary'
            }`}
        >
          {langLabels[lang]}
          {currentLang === lang && (
            <span className="absolute bottom-0 left-0 w-full h-0.5 bg-blue-400 rounded-t-full"></span>
          )}
        </button>
      ))}
    </div>
  );

  const renderSmallLanguageTabs = () => (
    <div className="flex bg-surface-raised rounded-lg p-1 mr-4">
      {languageOrder.map((lang) => (
        <button
          key={lang}
          type="button"
          onClick={() => setCurrentLang(lang)}
          className={`px-3 py-1 text-sm font-medium rounded-md transition-colors ${currentLang === lang
            ? 'bg-surface-hover text-fg shadow-sm'
            : 'text-fg-muted hover:text-fg-secondary'
            }`}
        >
          {lang.toUpperCase()}
        </button>
      ))}
    </div>
  );

  const steps = getSteps();

  // Insert Category step if user is partner or admin
  const effectiveSteps = (userRole === 'admin' || userRole === 'partner')
    ? [
      steps[0],
      { id: 1.5, title: t('publishModpack.steps.category'), icon: Layers, description: t('publishModpack.steps.categoryDesc') },
      ...steps.slice(1)
    ].map((s, i) => ({ ...s, id: i + 1 }))
    : steps;

  const {
    isParsing,
    validationData,
    showValidationDialog,
    setShowValidationDialog,
    manifestParsed,
    validationStatus,
    validateAndParseManifest,
    resetValidation
  } = useModpackValidation({
    onManifestParsed: (data) => {
      setFormData(prev => ({
        ...prev,
        name: {
          en: data.name || prev.name.en,
          es: data.name || prev.name.es
        },
        version: data.version || prev.version,
        minecraftVersion: data.minecraftVersion || prev.minecraftVersion,
        modloader: data.modloader || prev.modloader,
        modloaderVersion: data.modloaderVersion || prev.modloaderVersion,
        recommendedRam: data.recommendedRam
      }));
    }
  });

  // Download confirmation state
  const [showDownloadDialog, setShowDownloadDialog] = useState(false);
  const [pendingUploadedFiles, setPendingUploadedFiles] = useState<Map<string, File> | null>(null);
  const [isDownloadingZip, setIsDownloadingZip] = useState(false);
  // Loose files/folders dropped next to (or instead of) a ZIP, and their VirusTotal state
  const [droppedFiles, setDroppedFiles] = useState<DroppedFile[]>([]);
  const [dropScans, setDropScans] = useState<ScanMap>({});
  const [downloadProgress, setDownloadProgress] = useState(0);

  const checkDiscordAccess = async () => {
    setIsCheckingAccess(true);
    const account = await authService.getDiscordAccount();
    setDiscordAccount(account);
    setIsCheckingAccess(false);
    setIsCheckingAccess(false);

    // Check permissions and role
    const { role, partnerName } = await service.canManageModpacks();
    setUserRole(role);
    setPartnerName(partnerName || null);

    return account;
  };

  const handleLinkDiscord = async () => {
    setIsLinkingDiscord(true);
    try {
      await authService.linkDiscordAccount();
      setTimeout(async () => {
        await checkDiscordAccess();
        setIsLinkingDiscord(false);
      }, 2000);
    } catch (error) {
      console.error('Failed to link Discord:', error);
      toast.error(t('auth.discordLinkFailed'));
      setIsLinkingDiscord(false);
    }
  };

  useEffect(() => {
    const initializeAndSync = async () => {
      const account = await checkDiscordAccess();
      if (!account) return;

      const lastSync = account.lastSync ? new Date(account.lastSync) : null;
      const oneHourAgo = new Date(Date.now() - 60 * 60 * 1000);
      const needsSync = !lastSync || lastSync < oneHourAgo;

      if (needsSync) {
        try {
          await authService.ensureRolesFresh();
          const updatedAccount = await authService.getDiscordAccount();
          setDiscordAccount(updatedAccount);
        } catch (error) {
          console.error('Failed to sync roles:', error);
        }
      }
    };
    initializeAndSync();
  }, []);

  useEffect(() => {
    // Set default category and protection based on user role
    if (userRole === 'admin' && !formData.category) {
      setFormData(prev => ({
        ...prev,
        category: 'official',
        allowCustomMods: false,
        allowCustomResourcepacks: false,
      }));
    } else if (userRole === 'partner' && !formData.category) {
      setFormData(prev => ({
        ...prev,
        category: 'partner',
        allowCustomMods: false,
        allowCustomResourcepacks: false,
      }));
    } else if (userRole === 'user' && !formData.category) {
      setFormData(prev => ({
        ...prev,
        category: 'community',
        allowCustomMods: true,
        allowCustomResourcepacks: true,
      }));
    }
  }, [userRole]);

  // Validate modpack name/slug doesn't already exist
  useEffect(() => {
    const validateName = async () => {
      const name = formData.name.en.trim();
      if (!name || name.length < 3) {
        setNameError(null);
        return;
      }

      setIsCheckingName(true);
      try {
        const slug = name.toLowerCase().replace(/\s+/g, '-');

        const { data, error } = await supabase
          .from('modpacks')
          .select('id')
          .eq('slug', slug)
          .limit(1);

        if (error) {
          console.error('Error checking modpack name:', error);
          setNameError(null);
          return;
        }

        // The draft of an interrupted publication holds its own name
        let taken = Boolean(data && data.length > 0);
        if (taken && formData.category) {
          const { data: auth } = await supabase.auth.getUser();
          const own = auth?.user && storedDraft(auth.user.id, slug)?.id === (data as Array<{ id: string }>)[0].id;
          if (own) taken = (await resolveDraft(auth.user.id, slug, formData.category)).kind !== 'resume';
        }

        if (taken) {
          setNameError(t('publishModpack.validation.nameAlreadyExists'));
        } else {
          setNameError(null);
        }
      } catch (error) {
        console.error('Failed to validate name:', error);
      } finally {
        setIsCheckingName(false);
      }
    };

    // Debounce validation (only check after user stops typing for 500ms)
    const timeoutId = setTimeout(validateName, 500);
    return () => clearTimeout(timeoutId);
  }, [formData.name.en, formData.category, t]);


  const updateFormData = (field: string, value: any) => {
    setFormData(prev => ({ ...prev, [field]: value }));
  };

  const updateI18nField = (field: 'name' | 'shortDescription' | 'description', lang: 'en' | 'es', value: string) => {
    setFormData(prev => ({
      ...prev,
      [field]: { ...prev[field], [lang]: value }
    }));
  };

  const addFeature = () => {
    setFormData(prev => ({
      ...prev,
      features: [...prev.features, { title: { en: '', es: '' }, description: { en: '', es: '' }, icon: '' }]
    }));
  };

  const removeFeature = (index: number) => {
    setFormData(prev => ({
      ...prev,
      features: prev.features.filter((_, i) => i !== index)
    }));
  };

  const updateFeature = (index: number, field: 'title' | 'description', lang: 'en' | 'es', value: string) => {
    setFormData(prev => ({
      ...prev,
      features: prev.features.map((feature, i) =>
        i === index
          ? { ...feature, [field]: { ...feature[field], [lang]: value } }
          : feature
      )
    }));
  };

  const updateFeatureIcon = (index: number, icon: string) => {
    setFormData(prev => ({
      ...prev,
      features: prev.features.map((feature, i) =>
        i === index ? { ...feature, icon } : feature
      )
    }));
  };

  const handleZipFile = async (file: File) => {
    const fileName = file.name.toLowerCase();
    if (!fileName.endsWith('.zip') && !fileName.endsWith('.mrpack')) {
      toast.error(t('publishModpack.validation.zipRequired'));
      return;
    }
    setZipFile(file);
    resetValidation();
    // Added files belong to the previous ZIP
    setPendingUploadedFiles(null);
    await validateAndParseManifest(file);
    extractZipInstancePaths(file).then(setZipPaths).catch(() => {});
  };

  const handleDownloadUpdatedZip = async () => {
    if (!pendingUploadedFiles || !zipFile) return;

    setIsDownloadingZip(true);
    setDownloadProgress(0);
    let unlisten: (() => void) | undefined;

    try {
      const outputFileName = zipFile.name.endsWith('.mrpack')
        ? zipFile.name.replace('.mrpack', '_updated.mrpack')
        : zipFile.name.replace('.zip', '_updated.zip');

      const outputZipPath = await save({
        defaultPath: outputFileName,
        filters: [{
          name: 'Modpack File',
          extensions: ['zip', 'mrpack']
        }]
      });

      if (!outputZipPath) {
        return;
      }

      // First half of the bar: copying the files to disk. Second half: Rust writing the ZIP
      unlisten = await listen<{ current: number, total: number, stage: string, message: string }>('zip-progress', (event) => {
        const { current, total } = event.payload;
        setDownloadProgress(50 + Math.round((current / total) * 50));
      });

      await createZipWithOverrides({
        original: zipFile,
        addedFiles: pendingUploadedFiles.values(),
        outputPath: outputZipPath,
        onCopyProgress: (fraction) => setDownloadProgress(Math.round(fraction * 50)),
      });

      setDownloadProgress(100);
    } catch (error) {
      console.error('Error creating modpack with overrides:', error);
      toast.error(t('publishModpack.messages.uploadError', { error: String(error) }));
    } finally {
      unlisten?.();
      setIsDownloadingZip(false);
      setTimeout(() => setDownloadProgress(0), 500);
    }
    // Note: Don't clear pendingUploadedFiles here - they're still needed for publishing
  };

  const handleSkipDownload = () => {
    // Silently skip - don't show success toast for this background operation
  };

  // Calculate updated ZIP size with overrides
  const getUpdatedZipSize = (): number => {
    const droppedSize = droppedFiles.filter(f => f.selected).reduce((sum, f) => sum + f.file.size, 0);
    if (!zipFile || !pendingUploadedFiles || pendingUploadedFiles.size === 0) {
      return (zipFile?.size || 0) + (zipFile ? droppedSize : 0);
    }
    const uploadedFilesSize = Array.from(pendingUploadedFiles.values()).reduce((sum, file) => sum + file.size, 0);
    return zipFile.size + uploadedFilesSize + droppedSize;
  };

  // No base ZIP: the selection becomes a plain ZIP (paths at the root)
  const createZipFromDropped = async () => {
    const zip = new JSZip();
    await addSelectedToZip(zip, droppedFiles, '');
    const blob = await zip.generateAsync({ type: 'blob' });
    setDroppedFiles([]);
    setDropScans({});
    await handleZipFile(new File([blob], 'custom-modpack.zip', { type: 'application/zip' }));
  };

  const handleDragOver = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(true);
  };

  const handleDragLeave = (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
  };

  const handleDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
    // .zip / .mrpack as before, plus loose files and folders (checked path by path)
    const dropped = await collectDropped(e.dataTransfer);
    if (dropped.rejected.length > 0) {
      toast.error(t('publishModpack.droppedFiles.rejectedToast', { count: dropped.rejected.length }));
    }
    if (dropped.archive) {
      await handleZipFile(dropped.archive);
    }
    if (dropped.files.length > 0) {
      setDroppedFiles(prev => {
        const known = new Set(prev.map(f => f.path.toLowerCase()));
        return [...prev, ...dropped.files.filter(f => !known.has(f.path.toLowerCase()))];
      });
    } else if (!dropped.archive && dropped.rejected.length === 0) {
      toast.error(t('publishModpack.validation.dropZip'));
    }
  };

  const validateForm = (): boolean => {
    if (!formData.name.en || !formData.name.es) {
      toast.error(t('publishModpack.validation.nameRequired'));
      return false;
    }
    if (nameError) {
      toast.error(nameError);
      return false;
    }
    if (!formData.shortDescription.en || !formData.shortDescription.es) {
      toast.error(t('publishModpack.validation.shortDescRequired'));
      return false;
    }
    if (!formData.description.en || !formData.description.es) {
      toast.error(t('publishModpack.validation.fullDescRequired'));
      return false;
    }
    if (!formData.version) {
      toast.error(t('publishModpack.validation.versionRequired'));
      return false;
    }
    if (!formData.minecraftVersion) {
      toast.error(t('publishModpack.validation.minecraftVersionRequired'));
      return false;
    }
    if (!formData.modloaderVersion) {
      toast.error(t('publishModpack.validation.modloaderVersionRequired'));
      return false;
    }
    if (!formData.isComingSoon && !zipFile) {
      toast.error(t('publishModpack.validation.zipFileRequired'));
      return false;
    }
    // Protected mode: every dropped file that goes in must have been scanned and not blocked
    if (topProtectionMode === 'protected' && droppedFiles.some(f => {
      const st = dropScans[f.path]?.status;
      return f.selected && st !== 'clean' && st !== 'suspicious';
    })) {
      toast.error(t('publishModpack.droppedFiles.blockedPublish'));
      return false;
    }
    if (!logoFile) {
      toast.error(t('publishModpack.validation.logoRequired'));
      return false;
    }
    if (!bannerFile) {
      toast.error(t('publishModpack.validation.bannerRequired'));
      return false;
    }
    if ((userRole === 'admin' || userRole === 'partner') && !formData.category) {
      toast.error(t('publishModpack.validation.categoryRequired'));
      return false;
    }
    return true;
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (currentStep !== effectiveSteps.length) return; // Prevent submission if not on the final step
    if (!validateForm()) return;
    if (zipFile && validationStatus !== 'valid' && validationStatus !== 'plain') {
      toast.error(t(validationStatus === 'pending' ? 'errors.validationPending' : 'errors.validationRequired'));
      return;
    }

    try {
      await authService.ensureRolesFresh();
      const freshAccount = await checkDiscordAccess();
      if (!freshAccount || !freshAccount.isMember) {
        toast.error(t('publishModpack.validation.discordMemberRequired'));
        return;
      }
    } catch (error) {
      console.error('Failed to sync roles before publishing:', error);
      toast.error(t('publishModpack.validation.permissionError'));
      return;
    }

    setIsUploading(true);
    try {
      // Built before anything is created, so a failure leaves nothing half published
      let zipToUpload: File | null = null;
      if (zipFile) {
        try {
          zipToUpload = await prepareModpackZip(zipFile, pendingUploadedFiles?.values(), droppedFiles);
        } catch (error) {
          console.error('[ZIP] Failed to prepare the modpack:', error);
          toast.error(t('toast.zipOverridesFailed'));
          return;
        }
      }

      const slug = formData.name.en.toLowerCase().replace(/\s+/g, '-');
      const { data: auth } = await supabase.auth.getUser();
      if (!auth?.user) {
        toast.error(t('publishModpack.validation.permissionError'));
        return;
      }
      const resolution = await resolveDraft(auth.user.id, slug, formData.category!);
      if (resolution.kind === 'unverified' || resolution.kind === 'changed') {
        toast.error(t(resolution.kind === 'changed' ? 'publishModpack.messages.draftChanged' : 'publishModpack.messages.draftUnverified'), { duration: 10000 });
        return;
      }
      const { draft } = resolution;
      const modpackId = draft.id;
      const record = resolution.kind === 'resume' ? resolution.record : null;

      const details = {
        name: formData.name,
        shortDescription: formData.shortDescription,
        description: formData.description,
        version: formData.version,
        minecraftVersion: formData.minecraftVersion,
        modloader: formData.modloader,
        modloaderVersion: formData.modloaderVersion,
        recommendedRam: formData.recommendedRam,
        gamemode: formData.gamemode,
        serverIp: formData.serverIp,
        primaryColor: formData.primaryColor,
        isComingSoon: formData.isComingSoon,
        allowCustomMods: formData.allowCustomMods,
        allowCustomResourcepacks: formData.allowCustomResourcepacks,
        customProtectedPaths: formData.customProtectedPaths,
      };

      // What the server already holds of a draft being resumed
      let storedVersions: Array<{ version: string; file_url: string | null }> = [];
      let storedImages: string[] = [];
      if (record) {
        const [versions, images] = await Promise.all([
          (supabase as any).from('modpack_versions').select('version, file_url').eq('modpack_id', modpackId),
          (supabase as any).from('modpack_images').select('image_url').eq('modpack_id', modpackId),
        ]);
        if (versions.error || images.error) {
          toast.error(t('publishModpack.messages.draftUnverified'), { duration: 10000 });
          return;
        }
        storedVersions = versions.data ?? [];
        storedImages = (images.data ?? []).map((image: { image_url: string }) => image.image_url);
        // A second number would leave two versions in a pack that was never published
        if (storedVersions.length && !storedVersions.some(row => row.version === formData.version)) {
          toast.error(t('publishModpack.messages.draftVersionLocked', { version: storedVersions[0].version }), { duration: 10000 });
          return;
        }
      }

      if (!record) {
        const { success, error } = await service.createModpack({ id: modpackId, slug, category: formData.category!, ...details });
        if (!success) {
          // Handle specific database constraint errors
          if (error && typeof error === 'string' && error.includes('modpacks_slug_key')) {
            toast.error(t('publishModpack.messages.createError', { error: 'A modpack with this name already exists. Please choose a different name.' }));
          } else if (error && typeof error === 'string' && error.includes('duplicate key')) {
            toast.error(t('publishModpack.messages.createError', { error: 'This modpack name is already taken.' }));
          } else {
            toast.error(t('publishModpack.messages.createError', { error: error || 'Unknown error' }));
          }
          return;
        }
      }

      // From here the record exists: whatever fails, publishing again resumes it
      try {
        if (record) {
          const { success, error } = await service.updateModpack(modpackId, details);
          if (!success) throw new Error(error);
        }

        // Skips a file only if this very content was stored and the server still points at it
        const send = async (
          file: File, type: 'logo' | 'banner' | 'screenshot', isStored: (_url: string) => boolean,
          from: number, span: number, sortOrder?: number,
        ) => {
          const key = await inputsKey(type, [['', file]]);
          const previous = key ? draft.uploads[key] : undefined;
          if (previous && isStored(previous)) return previous;
          setUploadProgress(from);
          const result = await R2UploadService.uploadToR2(
            file, modpackId, type, (progress) => setUploadProgress(from + progress.percent * span / 100), sortOrder, undefined,
            (url) => {
              if (key) {
                draft.uploads[key] = url;
                saveDraft(draft);
              }
            },
          );
          return result.fileUrl;
        };

        if (logoFile) await send(logoFile, 'logo', url => record?.logo_url === url, 10, 10);
        if (bannerFile) await send(bannerFile, 'banner', url => record?.banner_url === url, 20, 10);
        const screenshots: string[] = [];
        for (let i = 0; i < screenshotFiles.length; i++) {
          const span = 10 / screenshotFiles.length;
          screenshots.push(await send(screenshotFiles[i], 'screenshot', url => storedImages.includes(url), 30 + i * span, span, i));
        }
        // Left by an earlier attempt with other files; nothing is deleted on its own
        const leftovers = storedImages.filter(url => !screenshots.includes(url)).length;

        if (formData.features.length > 0 || record) {
          setUploadProgress(40);
          if (await service.replaceModpackFeatures(modpackId, formData.features) !== 'done') {
            throw new Error(t('publishModpack.messages.featuresStep'));
          }
        }

        if (zipToUpload) {
          setUploadProgress(65);
          const official = formData.category === 'official';
          const initialChangelog = { en: 'Initial release', es: 'Lanzamiento inicial' };
          const key = await inputsKey('modpack', [
            ['zip', zipFile!],
            ...Array.from(pendingUploadedFiles?.values() ?? [], (file): [string, Blob] => [file.name, file]),
            ...droppedFiles.filter(file => file.selected).map((file): [string, Blob] => [file.path, file.file]),
          ]);
          const stored = storedVersions.find(row => row.version === formData.version);
          const alreadyThere = Boolean(stored && key && draft.uploads[key] === stored.file_url && record?.upload_status === 'completed');
          if (!alreadyThere) {
            // An official revision cannot be replaced
            if (official && stored) throw new Error(t('publishModpack.messages.officialZipChanged'));
            const uploadResult = await R2UploadService.uploadToR2(
              zipToUpload,
              modpackId,
              'modpack',
              (progress) => setUploadProgress(65 + (progress.percent * 0.25)),
              undefined,
              official ? {
                expectedVersion: formData.version,
                version: formData.version.trim(),
                changelog: initialChangelog,
                recommendedRam: formData.recommendedRam || undefined,
              } : undefined,
              (url) => {
                if (key) {
                  draft.uploads[key] = url;
                  saveDraft(draft);
                }
              },
            );

            if (!official) {
              const { data: rows, error: readError } = await (supabase as any)
                .from('modpack_versions').select('id, file_url').eq('modpack_id', modpackId).eq('version', formData.version);
              if (readError) throw new UploadUnconfirmed();
              const values = { file_url: uploadResult.fileUrl, file_size: uploadResult.fileSize };
              if (!rows?.length) {
                const { error } = await (supabase as any).from('modpack_versions').insert({
                  modpack_id: modpackId,
                  version: formData.version,
                  changelog_i18n: initialChangelog,
                  file_path: uploadResult.fileUrl,
                  ...values,
                });
                if (error) throw new Error(error.message);
              } else if (rows[0].file_url !== uploadResult.fileUrl) {
                const { data, error } = await (supabase as any)
                  .from('modpack_versions').update(values).eq('id', rows[0].id).select('id');
                if (error || !data?.length) throw new Error(error?.message ?? 'The version record was not updated');
              }
            }
          }

          setUploadProgress(90);
          const { success, error } = await service.updateModpack(modpackId, { isActive: false });
          if (!success) throw new Error(error);
          setUploadProgress(95);
        }

        clearDraft(draft);
        if (leftovers) toast(t('publishModpack.messages.leftoverScreenshots', { count: leftovers }), { duration: 10000 });
      } catch (error) {
        console.error('Publication incomplete:', error);
        const pending = error instanceof UploadUnconfirmed || error instanceof OfficialPublicationUnconfirmed;
        toast.error(t(pending ? 'publishModpack.messages.unconfirmed' : 'publishModpack.messages.incomplete', {
          error: error instanceof Error ? error.message : String(error),
        }), { duration: 12000 });
        setUploadProgress(0);
        return;
      }

      setUploadProgress(100);
      toast.success(t('publishModpack.messages.published'));
      // Reset state after a short delay
      setTimeout(() => {
        setUploadProgress(0);
        setPendingUploadedFiles(null); // Clean up uploaded files
        setDroppedFiles([]);
        setDropScans({});
        // Clear saved form data from localStorage
        localStorage.removeItem('publishModpackFormData');
        localStorage.removeItem('publishModpackFormStep');
        localStorage.removeItem('publishModpackFormLang');
        onNavigate?.('published-modpacks');
      }, 500);
    } catch (error) {
      console.error('Error creating modpack:', error);

      // Handle specific error types
      if (error instanceof Error) {
        if (error.message.includes('modpacks_slug_key')) {
          toast.error(t('toast.modpackNameExists'));
        } else if (error.message.includes('duplicate key')) {
          toast.error(t('toast.modpackNameTaken'));
        } else {
          toast.error(t('publishModpack.messages.createError', { error: error.message }));
        }
      } else {
        toast.error(t('publishModpack.messages.createError', { error: String(error) }));
      }
    } finally {
      setIsUploading(false);
    }
  };

  const nextStep = () => {
    if (currentStep < effectiveSteps.length) {
      // Validation for current step before moving to next
      const currentEffectiveStep = effectiveSteps.find(s => s.id === currentStep);
      if (currentEffectiveStep?.title === t('publishModpack.steps.upload') && !formData.isComingSoon && !zipFile) {
        toast.error(t('publishModpack.validation.zipFileOptionalMessage'));
        return;
      }
      if (currentEffectiveStep?.title === t('publishModpack.steps.category') && !formData.category) {
        toast.error(t('publishModpack.validation.categoryRequired'));
        return;
      }
      if (currentEffectiveStep?.title === t('publishModpack.steps.basicInfo')) {
        if (!formData.name.en || !formData.name.es) {
          toast.error(t('publishModpack.validation.nameRequired'));
          return;
        }
        if (nameError) {
          toast.error(nameError);
          return;
        }
        if (!formData.version || !formData.minecraftVersion || !formData.modloaderVersion) {
          toast.error(t('publishModpack.validation.allVersionsRequired'));
          return;
        }
      }
      if (currentEffectiveStep?.title === t('publishModpack.steps.details')) {
        if (!formData.shortDescription.en || !formData.shortDescription.es) {
          toast.error(t('publishModpack.validation.shortDescRequired'));
          return;
        }
        if (!formData.description.en || !formData.description.es) {
          toast.error(t('publishModpack.validation.fullDescRequired'));
          return;
        }
      }
      if (currentEffectiveStep?.title === t('publishModpack.steps.media')) {
        if (!logoFile) {
          toast.error(t('publishModpack.validation.logoRequired'));
          return;
        }
        if (!bannerFile) {
          toast.error(t('publishModpack.validation.bannerRequired'));
          return;
        }
      }
      setCurrentStep(prev => prev + 1);
      window.scrollTo(0, 0);
    }
  };

  const prevStep = () => {
    if (currentStep > 1) {
      setCurrentStep(prev => prev - 1);
      window.scrollTo(0, 0);
    }
  };

  const handleClose = () => {
    try {
      localStorage.removeItem('publishModpackFormData');
      localStorage.removeItem('publishModpackFormStep');
      localStorage.removeItem('publishModpackFormLang');
    } catch (e) {
      console.warn('Failed to clear form state:', e);
    }
    onNavigate?.('published-modpacks');
  };

  return (
    <div className="mx-auto w-full max-w-5xl p-4 lg:p-6 xl:max-w-[88rem]">
      <div className="mb-6 flex items-center justify-between">
        <h1 className="text-2xl font-bold text-fg">
          {t('publishModpack.title')}
        </h1>
        <button
          type="button"
          onClick={handleClose}
          aria-label={t('publishModpack.buttons.cancel')}
          className="p-2 text-fg-muted hover:text-fg-secondary rounded-lg hover:bg-surface transition-colors"
        >
          <X className="w-6 h-6" aria-hidden="true" />
        </button>
      </div>

      {/* Maximized window: steps | form | live preview. Normal window: one column. */}
      <div className="xl:grid xl:grid-cols-[13rem_minmax(0,1fr)_21rem] xl:gap-8">
        <aside className="hidden xl:block">
          <div className="sticky top-6">
            <PublishStepper steps={effectiveSteps} currentStep={currentStep} />
          </div>
        </aside>

        <div className="min-w-0">
          <div className="mb-6 xl:hidden">
            <PublishStepper steps={effectiveSteps} currentStep={currentStep} />
          </div>

      {isCheckingAccess && (
        <div className="bg-surface rounded-lg p-8 shadow-md text-center mb-6">
          <div className="animate-spin rounded-full h-12 w-12 border-b-2 border-indigo-600 mx-auto mb-4"></div>
          <p className="text-fg-muted">{t('publishModpack.checkingAccess')}</p>
        </div>
      )}

      {/* No Discord Account Linked */}
      {!isCheckingAccess && !discordAccount && (
        <div className="bg-yellow-900/20 border border-yellow-800 rounded-lg p-6 shadow-md mb-6">
          <div className="flex items-start space-x-3">
            <AlertCircle className="w-6 h-6 text-yellow-400 flex-shrink-0 mt-1" />
            <div className="flex-1">
              <h3 className="text-lg font-semibold text-yellow-200 mb-2">
                {t('publishModpack.alerts.discordRequired')}
              </h3>
              <p className="text-yellow-300 mb-4">
                {t('publishModpack.alerts.discordRequiredDesc')}
              </p>
              <button
                onClick={handleLinkDiscord}
                disabled={isLinkingDiscord}
                className="inline-flex items-center gap-2 px-4 py-2 bg-yellow-600 hover:bg-yellow-700 disabled:bg-yellow-500 disabled:cursor-not-allowed text-fg rounded-lg transition-colors"
              >
                {isLinkingDiscord ? t('publishModpack.buttons.linking') : t('publishModpack.buttons.linkDiscord')}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Has Discord but Not Member of Server */}
      {!isCheckingAccess && discordAccount && !discordAccount.isMember && (
        <div className="bg-yellow-900/20 border border-yellow-800 rounded-lg p-6 shadow-md mb-6">
          <div className="flex items-start space-x-3">
            <AlertCircle className="w-6 h-6 text-yellow-400 flex-shrink-0 mt-1" />
            <div className="flex-1">
              <h3 className="text-lg font-semibold text-yellow-200 mb-2">
                {t('publishModpack.alerts.joinServer')}
              </h3>
              <p className="text-yellow-300 mb-4">
                {t('publishModpack.alerts.joinServerDesc')}
              </p>
              <a
                href="https://discord.gg/5wwpdpu83K"
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-2 px-4 py-2 bg-indigo-600 hover:bg-indigo-700 text-fg rounded-lg transition-colors"
              >
                {t('publishModpack.buttons.joinDiscord')}
              </a>
            </div>
          </div>
        </div>
      )}

      {/* Is Member but Not Partner/Admin (Regular User) */}
      {!isCheckingAccess && discordAccount && discordAccount.isMember && (userRole === 'user' || userRole === null) && (
        <div className="bg-blue-900/20 border border-blue-800 rounded-lg p-6 shadow-md mb-6">
          <div className="flex items-start space-x-3">
            <Info className="w-6 h-6 text-accent flex-shrink-0 mt-1" />
            <div className="flex-1">
              <h3 className="text-lg font-semibold text-blue-200 mb-2">
                {t('publishModpack.alerts.comingSoonTitle')}
              </h3>
              <p className="text-accent mb-2">
                {t('publishModpack.alerts.comingSoonDesc')}
              </p>
              <p className="text-accent">
                {t('publishModpack.alerts.comingSoonNote')}
              </p>
            </div>
          </div>
        </div>
      )}

      <form className="space-y-8">
        {/* Step 1: Upload ZIP File */}
        {currentStep === 1 && (
          <div className="space-y-6 animate-fade-in">
            {/* Coming Soon Status Checkbox */}
            <div className="bg-surface rounded-lg p-6 shadow-md">
              <h3 className="text-lg font-semibold mb-4 text-fg">{t('publishModpack.status.title')}</h3>
              <div className="flex items-start gap-3">
                <input
                  type="checkbox"
                  id="isComingSoon"
                  checked={formData.isComingSoon || false}
                  onChange={(e) => updateFormData('isComingSoon', e.target.checked)}
                  className="mt-1 w-5 h-5 text-blue-600 rounded focus:ring-blue-600 ring-offset-gray-800 focus:ring-2 bg-surface-raised border-line-strong"
                />
                <label htmlFor="isComingSoon" className="flex-1 text-sm text-fg-secondary">
                  <span className="font-medium text-fg">{t('publishModpack.status.comingSoon')}</span>
                  <p className="text-fg-muted mt-1">
                    {t('publishModpack.status.comingSoonDesc')}
                  </p>
                </label>
              </div>
            </div>

            {/* Upload ZIP Section */}
            <div className="bg-surface rounded-lg p-4 shadow-md">
              <h2 className="text-lg font-semibold mb-3 text-fg">
                {t('publishModpack.steps.uploadDesc')} {formData.isComingSoon && <span className="text-xs text-fg-muted font-normal">{t('publishModpack.upload.optional')}</span>}
              </h2>
              <div
                onDragOver={handleDragOver}
                onDragLeave={handleDragLeave}
                onDrop={handleDrop}
                onClick={() => fileInputRef.current?.click()}
                className={`
              relative border-2 border-dashed rounded-lg p-6 text-center cursor-pointer transition-all duration-200 min-h-0
              ${isDragging
                    ? 'border-blue-500 bg-blue-900/20'
                    : 'border-line-strong hover:border-blue-500 hover:bg-surface/50'
                  }
            `}
              >
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".zip,.mrpack"
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    if (file) handleZipFile(file);
                  }}
                  className="hidden"
                  required
                />
                <div className="flex flex-col items-center gap-2">
                  {isParsing ? (
                    <>
                      <div className="animate-spin rounded-full h-10 w-10 border-b-4 border-blue-600"></div>
                      <p className="text-sm text-fg-muted font-medium">{t('publishModpack.upload.parsing')}</p>
                    </>
                  ) : zipFile ? (
                    <div className="flex items-center justify-between w-full gap-3">
                      <div className="flex items-center gap-2 flex-1">
                        <div className="w-12 h-12 bg-green-900/30 rounded-lg flex items-center justify-center flex-shrink-0">
                          <FileArchive className="w-6 h-6 text-green-400" />
                        </div>
                        <div className="text-left min-w-0">
                          <p className="text-sm font-semibold text-fg truncate max-w-full px-2">{zipFile.name}</p>
                          <div className="flex items-center gap-1.5">
                            <p className="text-xs text-fg-muted">
                              {(getUpdatedZipSize() / 1024 / 1024).toFixed(2)} MB
                            </p>
                            {pendingUploadedFiles && pendingUploadedFiles.size > 0 && (
                              <span className="text-xs bg-blue-900/40 text-accent px-1.5 py-0.5 rounded font-medium">
                                +{pendingUploadedFiles.size}
                              </span>
                            )}
                          </div>
                        </div>
                      </div>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          setZipFile(null);
                          resetValidation();
                          if (fileInputRef.current) fileInputRef.current.value = '';
                        }}
                        className="p-2 text-fg-muted hover:text-red-400 hover:bg-red-900/20 rounded-lg transition-colors flex-shrink-0"
                        title={t('publishModpack.upload.remove')}
                      >
                        <X className="w-5 h-5" />
                      </button>
                    </div>
                  ) : (
                    <>
                      <Upload className="w-8 h-8 text-accent mb-1" />
                      <div>
                        <p className="text-sm font-semibold text-fg">
                          {t('publishModpack.upload.dragDropAlt')}
                        </p>
                        <p className="text-xs text-fg-muted mt-0.5">
                          {t('publishModpack.upload.formatInfo')}
                        </p>
                      </div>
                    </>
                  )}
                </div>
              </div>
            </div>

            {droppedFiles.length > 0 && (
              <DroppedFilesPanel
                files={droppedFiles}
                onFilesChange={setDroppedFiles}
                scans={dropScans}
                onScansChange={setDropScans}
                protectedMode={topProtectionMode === 'protected'}
                hasArchive={!!zipFile}
                onCreateZip={createZipFromDropped}
                onClear={() => { setDroppedFiles([]); setDropScans({}); }}
              />
            )}

            {isUploading && (
              <div className="mt-6">
                <div className="flex justify-between mb-2">
                  <span className="text-sm font-medium text-fg-secondary">
                    {t('publishModpack.upload.uploading')}
                  </span>
                  <span className="text-sm font-medium text-fg-secondary">
                    {Math.round(uploadProgress)}%
                  </span>
                </div>
                <div className="w-full bg-surface-raised rounded-full h-2.5 overflow-hidden">
                  <div
                    className="bg-blue-600 h-2.5 rounded-full transition-all duration-200"
                    style={{ width: `${uploadProgress}%` }}
                  ></div>
                </div>
              </div>
            )}
          </div>
        )}

        {/* Step 1.5: Category Selection (Partner/Admin only) */}
        {currentStep === 2 && (userRole === 'admin' || userRole === 'partner') && (
          <div className="space-y-6 animate-fade-in">
            <div className="bg-surface rounded-lg p-6 shadow-sm">
              <h2 className="text-xl font-semibold mb-6 text-fg">{t('publishModpack.steps.categoryDesc')}</h2>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
                {userRole === 'admin' && (
                  <div
                    onClick={() => {
                      updateFormData('category', 'official');
                      // Auto-disable user modifications for official modpacks
                      setFormData(prev => ({
                        ...prev,
                        category: 'official',
                        allowCustomMods: false,
                        allowCustomResourcepacks: false,
                      }));
                    }}
                    className={`p-6 rounded-lg border-2 cursor-pointer transition-all ${formData.category === 'official'
                      ? 'border-blue-500 bg-blue-900/20'
                      : 'border-line hover:border-blue-300'
                      }`}
                  >
                    <div className="flex items-center gap-3 mb-3">
                      <div className="p-2 bg-blue-900 rounded-lg text-accent">
                        <Package className="w-6 h-6" />
                      </div>
                      <h3 className="font-semibold text-fg">{t('publishModpack.category.official')}</h3>
                    </div>
                    <p className="text-sm text-fg-muted">
                      {t('publishModpack.category.officialDesc')}
                    </p>
                  </div>
                )}

                {userRole === 'partner' && (
                  <div
                    onClick={() => {
                      updateFormData('category', 'partner');
                      // Auto-disable user modifications for partner modpacks
                      setFormData(prev => ({
                        ...prev,
                        category: 'partner',
                        allowCustomMods: false,
                        allowCustomResourcepacks: false,
                      }));
                    }}
                    className={`p-6 rounded-lg border-2 cursor-pointer transition-all ${formData.category === 'partner'
                      ? 'border-purple-500 bg-purple-900/20'
                      : 'border-line hover:border-purple-300'
                      }`}
                  >
                    <div className="flex items-center gap-3 mb-3">
                      <div className="p-2 bg-purple-900 rounded-lg text-purple-400">
                        <Layers className="w-6 h-6" />
                      </div>
                      <h3 className="font-semibold text-fg">{t('publishModpack.category.partner')}</h3>
                    </div>
                    <p className="text-sm text-fg-muted">
                      {t('publishModpack.category.partnerDesc')}
                      {partnerName && (
                        <span className="block mt-1 font-medium text-purple-400">
                          {t('publishModpack.category.partnerInfo', { name: partnerName })}
                        </span>
                      )}
                    </p>
                  </div>
                )}

                {(userRole === 'admin' || userRole === 'partner') && (
                  <div
                    onClick={() => {
                      updateFormData('category', 'community');
                      // Auto-enable user modifications for community modpacks
                      setFormData(prev => ({
                        ...prev,
                        category: 'community',
                        allowCustomMods: true,
                        allowCustomResourcepacks: true,
                      }));
                    }}
                    className={`p-6 rounded-lg border-2 cursor-pointer transition-all ${formData.category === 'community'
                      ? 'border-green-500 bg-green-900/20'
                      : 'border-line hover:border-green-300'
                      }`}
                  >
                    <div className="flex items-center gap-3 mb-3">
                      <div className="p-2 bg-green-900 rounded-lg text-green-400">
                        <Globe className="w-6 h-6" />
                      </div>
                      <h3 className="font-semibold text-fg">{t('publishModpack.category.community')}</h3>
                    </div>
                    <p className="text-sm text-fg-muted">
                      {t('publishModpack.category.communityDesc')}
                      {discordAccount?.username && (
                        <span className="block mt-1 font-medium text-green-400">
                          {t('publishModpack.category.communityInfo', { name: discordAccount.globalName || discordAccount.username })}
                        </span>
                      )}
                    </p>
                  </div>
                )}
              </div>



              {/* Stability & Protection Section (Shield UI) */}
              <div className="mt-8">
                <div className="flex items-center space-x-3 mb-4">
                  <Shield className="w-5 h-5 text-accent" />
                  <h3 className="text-fg text-lg font-semibold">{t('profileOptions.stability.title')}</h3>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-2 gap-4 mb-4">
                  {/* Protected (Recommended) */}
                  <button
                    type="button"
                    onClick={() => {
                      setTopProtectionMode('protected');
                      setFormData(prev => ({
                        ...prev,
                        allowCustomMods: false,
                        allowCustomResourcepacks: false,
                      }));
                    }}
                    className={`flex flex-col items-start p-5 rounded-xl border transition-all text-left group ${topProtectionMode === 'protected'
                      ? 'border-blue-500 bg-blue-900/20'
                      : 'border-line hover:border-blue-800 bg-surface/50'
                      }`}
                  >
                    <div className="flex items-center gap-2 mb-2">
                      <Shield className={`w-5 h-5 ${topProtectionMode === 'protected' ? 'text-accent' : 'text-fg-muted'}`} />
                      <span className={`font-bold ${topProtectionMode === 'protected' ? 'text-fg' : 'text-fg-muted'}`}>
                        {t('profileOptions.stability.protected')}
                      </span>
                    </div>
                    <p className="text-sm text-fg-muted leading-relaxed">
                      {t('profileOptions.stability.protectedDesc')}
                    </p>
                  </button>

                  {/* Open */}
                  <button
                    type="button"
                    onClick={() => {
                      setTopProtectionMode('open');
                      setShowAdvancedProtection(false);
                      setFormData(prev => ({
                        ...prev,
                        allowCustomMods: true,
                        allowCustomResourcepacks: true,
                      }));
                    }}
                    className={`flex flex-col items-start p-5 rounded-xl border transition-all text-left group ${topProtectionMode === 'open'
                      ? 'border-emerald-500 bg-emerald-50 bg-emerald-900/20'
                      : 'border-line hover:border-emerald-400 hover:border-emerald-800 bg-surface/50'
                      }`}
                  >
                    <div className="flex items-center gap-2 mb-2">
                      <ShieldOff className={`w-5 h-5 ${topProtectionMode === 'open' ? 'text-emerald-500' : 'text-fg-muted'}`} />
                      <span className={`font-bold ${topProtectionMode === 'open' ? 'text-fg' : 'text-fg-muted'}`}>
                        {t('profileOptions.stability.open')}
                      </span>
                    </div>
                    <p className="text-sm text-fg-muted leading-relaxed">
                      {t('profileOptions.stability.openDesc')}
                    </p>
                  </button>
                </div>

                {/* Advanced Mode Toggle */}
                {topProtectionMode === 'protected' && <div className="border-t border-line pt-4">
                  <button
                    type="button"
                    onClick={() => setShowAdvancedProtection(!showAdvancedProtection)}
                    className="flex items-center justify-between w-full text-fg-muted hover:text-accent transition-colors text-sm font-medium"
                  >
                    <span className="flex items-center gap-2">
                      <Settings className="w-4 h-4" />
                      {t('profileOptions.stability.advancedMode')}
                    </span>
                    {showAdvancedProtection ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
                  </button>

                  {showAdvancedProtection && (
                    <div className="mt-4 space-y-3 bg-app/40 p-4 rounded-xl border border-line/50 animate-fade-in text-fg">
                      <table className="w-full text-sm">
                        <thead>
                          <tr className="text-fg-muted border-b border-line">
                            <th className="text-left font-medium pb-2">{t('profileOptions.stability.foldersTable.folder')}</th>
                            <th className="text-right font-medium pb-2">{t('profileOptions.stability.foldersTable.status')}</th>
                          </tr>
                        </thead>
                        <tbody className="divide-y divide-line/50">
                          <tr>
                            <td className="py-2.5 font-medium">/mods</td>
                            <td className="py-2.5 text-right">
                              <button
                                type="button"
                                onClick={() => updateFormData('allowCustomMods', !formData.allowCustomMods)}
                                className={`text-xs px-2.5 py-1 rounded-lg font-medium transition-colors ${!formData.allowCustomMods
                                  ? 'bg-blue-900/40 text-accent'
                                  : 'bg-surface-raised text-fg-muted'
                                  }`}
                              >
                                {!formData.allowCustomMods ? t('profileOptions.stability.protected') : t('profileOptions.stability.foldersTable.unprotected')}
                              </button>
                            </td>
                          </tr>
                          <tr>
                            <td className="py-2.5 font-medium">/resourcepacks</td>
                            <td className="py-2.5 text-right">
                              <button
                                type="button"
                                onClick={() => updateFormData('allowCustomResourcepacks', !formData.allowCustomResourcepacks)}
                                className={`text-xs px-2.5 py-1 rounded-lg font-medium transition-colors ${!formData.allowCustomResourcepacks
                                  ? 'bg-blue-900/40 text-accent'
                                  : 'bg-surface-raised text-fg-muted'
                                  }`}
                              >
                                {!formData.allowCustomResourcepacks ? t('profileOptions.stability.protected') : t('profileOptions.stability.foldersTable.unprotected')}
                              </button>
                            </td>
                          </tr>

                          <tr>
                            <td className="py-2.5 font-medium text-fg-secondary">{t('common.customPaths')}</td>
                            <td className="py-2.5 text-right">
                              <div className="flex flex-col items-end gap-1.5">
                                {(formData.customProtectedPaths?.length ?? 0) > 0 && (
                                  <div className="flex flex-wrap gap-1 justify-end">
                                    {formData.customProtectedPaths!.map((p, i) => {
                                      const status = classifyProtectedPath(p);
                                      const isVolatile = status !== 'ok';
                                      const warnText = status === 'blocked' ? t('profileOptions.stability.customPaths.blocked') : t('profileOptions.stability.customPaths.volatileWarn');
                                      return (
                                        <span key={i} title={isVolatile ? warnText : undefined} className={`inline-flex items-center gap-1 text-[11px] px-2 py-0.5 rounded-md font-medium ${status === 'blocked' ? 'bg-red-900/40 text-red-400 line-through cursor-help' : isVolatile ? 'bg-amber-900/40 text-amber-400 cursor-help' : 'bg-blue-900/40 text-accent'}`}>
                                          {p}
                                          <button type="button" onClick={() => updateFormData('customProtectedPaths', formData.customProtectedPaths!.filter((_, j) => j !== i))} className="hover:text-red-500 transition-colors">×</button>
                                        </span>
                                      );
                                    })}
                                  </div>
                                )}
                                <PathAutocompleteInput
                                  suggestions={[...new Set([...zipPaths, ...COMMON_INSTANCE_PATHS])]}
                                  onAdd={(rawPath) => {
                                    const p = normalizeProtectedPath(rawPath);
                                    const status = classifyProtectedPath(p);
                                    if (status === 'blocked') {
                                      toast.error(t('profileOptions.stability.customPaths.blocked'), { duration: 6000 });
                                      return;
                                    }
                                    const merged = Array.from(new Set([...(formData.customProtectedPaths ?? []), p]));
                                    updateFormData('customProtectedPaths', merged);
                                    if (status === 'risky') {
                                      toast(t('profileOptions.stability.customPaths.volatileWarn'), {
                                        style: { background: '#fffbeb', color: '#92400e', border: '1px solid #fde68a', fontSize: '13px' },
                                        duration: 6000,
                                      });
                                    }
                                  }}
                                  placeholder={t('common.examplePaths')}
                                />
                                <p className="text-[11px] text-fg-muted text-right">
                                  {t('profileOptions.stability.customPaths.hint')}
                                </p>
                              </div>
                            </td>
                          </tr>
                        </tbody>
                      </table>
                    </div>
                  )}
                </div>}
              </div>
            </div>
          </div>
        )}

        {/* Step 2: Basic Information */}
        {((userRole !== 'admin' && userRole !== 'partner' && currentStep === 2) ||
          ((userRole === 'admin' || userRole === 'partner') && currentStep === 3)) && (
            <div className="space-y-6 animate-fade-in">
              <div className="bg-surface rounded-lg p-6 shadow-md">
                <h2 className="text-xl font-semibold mb-4 text-fg">
                  {t('publishModpack.steps.basicInfo')}
                </h2>
                {renderLanguageTabs()}
                <FormField label={<>{t('publishModpack.basicInfo.name')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary" className="mb-4">
                  {(field) => (
                    <>
                      <div className="relative">
                        <input
                          {...field}
                          type="text"
                          value={formData.name[currentLang]}
                          onChange={(e) => updateI18nField('name', currentLang, e.target.value)}
                          className={`w-full px-4 py-2 border rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow ${nameError
                            ? 'border-red-500'
                            : 'border-line-strong'
                            }`}
                          required
                          aria-invalid={nameError ? true : undefined}
                          aria-describedby={nameError ? `${field.id}-error` : undefined}
                          placeholder={currentLang === 'en' ? 'My Awesome Modpack' : 'Mi Increíble Modpack'}
                        />
                        {isCheckingName && (
                          <div className="absolute right-3 top-1/2 transform -translate-y-1/2">
                            <div className="animate-spin rounded-full h-4 w-4 border-b-2 border-blue-500"></div>
                          </div>
                        )}
                      </div>
                      {
                        nameError && (
                          <p id={`${field.id}-error`} role="alert" className="text-red-500 text-sm mt-1 flex items-center gap-1">
                            <AlertCircle className="w-4 h-4" />
                            {nameError}
                          </p>
                        )
                      }
                    </>
                  )}
                </FormField>
              </div >
              <div className="bg-surface rounded-lg p-6 shadow-md">
                <h2 className="text-xl font-semibold mb-4 text-fg">
                  {t('publishModpack.basicInfo.title')}
                </h2>
                <p className="text-sm text-fg-muted mb-6 flex items-center gap-2">
                  <Info className="w-4 h-4" />
                  {manifestParsed ? t('publishModpack.basicInfo.autoFilled') : t('publishModpack.basicInfo.autoFilledOnUpload')}
                </p>
                <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
                  <FormField label={<>{t('publishModpack.basicInfo.version')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <input
                        {...field}
                        type="text"
                        value={formData.version}
                        onChange={(e) => updateFormData('version', e.target.value)}
                        className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                        required
                        placeholder="1.0.0"
                      />
                    )}
                  </FormField>
                  <FormField label={<>{t('publishModpack.basicInfo.minecraftVersion')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <input
                        {...field}
                        type="text"
                        value={formData.minecraftVersion}
                        onChange={(e) => updateFormData('minecraftVersion', e.target.value)}
                        className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                        required
                        placeholder="1.20.1"
                      />
                    )}
                  </FormField>
                  <FormField label={<>{t('publishModpack.basicInfo.modloader')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <select
                        {...field}
                        value={formData.modloader}
                        onChange={(e) => updateFormData('modloader', e.target.value)}
                        className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                      >
                        <option value="forge">Forge</option>
                        <option value="fabric">Fabric</option>
                        <option value="neoforge">NeoForge</option>
                        <option value="quilt">Quilt</option>
                      </select>
                    )}
                  </FormField>
                  <FormField label={<>{t('publishModpack.basicInfo.modloaderVersion')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <input
                        {...field}
                        type="text"
                        value={formData.modloaderVersion}
                        onChange={(e) => updateFormData('modloaderVersion', e.target.value)}
                        className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                        required
                        placeholder="47.2.0"
                      />
                    )}
                  </FormField>
                  <FormField label={<>{t('publishModpack.basicInfo.gamemode')} {t('publishModpack.basicInfo.gamemodeOptional')}</>} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <input
                        {...field}
                        type="text"
                        value={formData.gamemode || ''}
                        onChange={(e) => updateFormData('gamemode', e.target.value)}
                        className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                        placeholder={t('common.exampleGamemode')}
                      />
                    )}
                  </FormField>
                  <FormField label={<>{t('publishModpack.basicInfo.serverIp')} {t('publishModpack.basicInfo.serverIpOptional')}</>} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <input
                        {...field}
                        type="text"
                        value={formData.serverIp || ''}
                        onChange={(e) => updateFormData('serverIp', e.target.value)}
                        className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                        placeholder="play.example.com"
                      />
                    )}
                  </FormField>
                  <FormField label={t('publishModpack.basicInfo.primaryColor')} labelClassName="block font-medium mb-2 text-fg-secondary">
                    {(field) => (
                      <div className="flex gap-4 items-center">
                        <input
                          {...field}
                          type="color"
                          value={formData.primaryColor}
                          onChange={(e) => updateFormData('primaryColor', e.target.value)}
                          className="w-12 h-12 p-1 border border-line-strong rounded-lg bg-surface-raised cursor-pointer"
                        />
                        <span className="text-fg-muted font-mono">{formData.primaryColor}</span>
                      </div>
                    )}
                  </FormField>
                </div>
              </div>
            </div>
          )}

        {/* Step 3: Details (Descriptions & Features) */}
        {
          ((userRole !== 'admin' && userRole !== 'partner' && currentStep === 3) ||
            ((userRole === 'admin' || userRole === 'partner') && currentStep === 4)) && (
            <div className="space-y-6 animate-fade-in">
              <div className="bg-surface rounded-lg p-6 shadow-md">
                <h2 className="text-xl font-semibold mb-4 text-fg">
                  {t('publishModpack.steps.details')}
                </h2>
                {renderLanguageTabs()}
                <FormField label={<>{t('publishModpack.details.shortDescription')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary" className="mb-4" hint={<>{formData.shortDescription[currentLang].length}/50 - {t('publishModpack.details.shortDescriptionHelper')}</>}>
                  {(field) => (
                    <input
                      {...field}
                      type="text"
                      required
                      maxLength={50}
                      value={formData.shortDescription[currentLang]}
                      onChange={(e) => updateI18nField('shortDescription', currentLang, e.target.value)}
                      className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 transition-shadow"
                      placeholder={currentLang === 'en' ? 'A brief description...' : 'Una breve descripción...'}
                    />
                  )}
                </FormField>
                <FormField label={<>{t('publishModpack.details.fullDescription')} <span className="text-red-500">*</span></>} labelClassName="block font-medium mb-2 text-fg-secondary" className="mb-4" hint={<>{formData.description[currentLang].length}/380 - {t('publishModpack.details.fullDescriptionHelper')}</>}>
                  {(field) => (
                    <textarea
                      {...field}
                      required
                      maxLength={380}
                      value={formData.description[currentLang]}
                      onChange={(e) => updateI18nField('description', currentLang, e.target.value)}
                      className="w-full px-4 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 min-h-[150px] transition-shadow"
                      placeholder={currentLang === 'en' ? 'Full description...' : 'Descripción completa...'}
                    />
                  )}
                </FormField>
              </div>
              <div className="bg-surface rounded-lg p-6 shadow-md">
                <div className="flex justify-between items-center mb-4">
                  <h2 className="text-xl font-semibold text-fg">
                    {t('publishModpack.details.features')}
                  </h2>
                  <div className="flex gap-2">
                    {renderSmallLanguageTabs()}
                    <button
                      type="button"
                      onClick={addFeature}
                      className="flex items-center gap-2 px-4 py-2 bg-green-600 text-fg rounded-lg hover:bg-green-700 transition-colors text-sm font-medium"
                    >
                      <Plus className="w-4 h-4" />
                      {t('publishModpack.details.addFeature')}
                    </button>
                  </div>
                </div>
                {formData.features.length === 0 ? (
                  <div className="text-center py-8 border-2 border-dashed border-line rounded-lg">
                    <p className="text-fg-muted">
                      {t('publishModpack.details.noFeatures')}
                    </p>
                  </div>
                ) : (
                  <div className="space-y-4">
                    {formData.features.map((feature, index) => (
                      <div key={index} className="p-4 border border-line-strong rounded-lg relative bg-surface-raised/50">
                        <button
                          type="button"
                          onClick={() => removeFeature(index)}
                          className="absolute top-2 right-2 p-1 text-red-600 hover:bg-red-900 rounded transition-colors"
                          title={t('publishModpack.upload.remove')}
                        >
                          <X className="w-5 h-5" />
                        </button>
                        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                          <FormField label={<>{t('publishModpack.details.featureTitle')} ({currentLang.toUpperCase()})</>}>
                            {(field) => (
                              <input
                                {...field}
                                type="text"
                                value={feature.title[currentLang]}
                                onChange={(e) => updateFeature(index, 'title', currentLang, e.target.value)}
                                className="w-full px-3 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500"
                                placeholder={currentLang === 'en' ? 'Feature title' : 'Título de la característica'}
                              />
                            )}
                          </FormField>
                          <FormField label={t('publishModpack.details.featureIcon')}>
                            {(field) => (
                              <input
                                {...field}
                                type="text"
                                value={feature.icon}
                                onChange={(e) => updateFeatureIcon(index, e.target.value)}
                                className="w-full px-3 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500"
                                placeholder={t('common.exampleFeatureIcon')}
                              />
                            )}
                          </FormField>
                          <FormField label={<>{t('publishModpack.details.featureDescription')} ({currentLang.toUpperCase()})</>} className="md:col-span-2">
                            {(field) => (
                              <textarea
                                {...field}
                                value={feature.description[currentLang]}
                                onChange={(e) => updateFeature(index, 'description', currentLang, e.target.value)}
                                className="w-full px-3 py-2 border border-line-strong rounded-lg bg-surface-raised text-fg focus:ring-2 focus:ring-blue-500 h-20"
                                placeholder={currentLang === 'en' ? 'Feature description' : 'Descripción de la característica'}
                              />
                            )}
                          </FormField>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

        {/* Step 4: Media */}
        {
          ((userRole !== 'admin' && userRole !== 'partner' && currentStep === 4) ||
            ((userRole === 'admin' || userRole === 'partner') && currentStep === 5)) && (
            <div className="space-y-6 animate-fade-in">
              <div className="bg-surface rounded-lg p-6 shadow-md">
                <h2 className="text-xl font-semibold mb-6 text-fg">
                  {t('publishModpack.steps.media')}
                </h2>
                <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
                  <div>
                    <label htmlFor={logoInputId} className="block font-medium mb-2 text-fg-secondary">
                      {t('publishModpack.media.logo')} <span className="text-red-500">*</span>
                    </label>
                    <div
                      onDragOver={(e) => { e.preventDefault(); setIsDraggingLogo(true); }}
                      onDragLeave={(e) => { e.preventDefault(); setIsDraggingLogo(false); }}
                      onDrop={(e) => {
                        e.preventDefault();
                        setIsDraggingLogo(false);
                        const files = Array.from(e.dataTransfer.files).filter(f => f.type.startsWith('image/'));
                        if (files.length > 0) {
                          setLogoFile(files[0]);
                        }
                      }}
                      className={`border-2 border-dashed rounded-lg p-4 text-center transition-colors cursor-pointer relative group h-48 flex flex-col items-center justify-center ${isDraggingLogo
                        ? 'border-blue-500 bg-blue-900/20'
                        : 'border-line-strong hover:bg-surface-raised/50'
                        }`}
                    >
                      <input
                        id={logoInputId}
                        type="file"
                        accept="image/*"
                        onChange={(e) => setLogoFile(e.target.files?.[0] || null)}
                        className="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                      />
                      {logoFile ? (
                        <div className="relative z-10 w-full h-full flex flex-col items-center justify-center">
                          <img
                            src={URL.createObjectURL(logoFile)}
                            alt={t('publishModpack.media.logoPreview')}
                            className="w-24 h-24 object-contain mb-2 rounded-lg"
                          />
                          <p className="text-sm font-medium text-fg truncate max-w-full px-2">{logoFile.name}</p>
                          <p className="text-xs text-fg-muted">{(logoFile.size / 1024).toFixed(1)} KB</p>
                        </div>
                      ) : (
                        <div className="py-2">
                          <ImageIcon className="w-10 h-10 text-fg-muted mx-auto mb-2" />
                          <p className="text-sm text-fg-muted">{t('publishModpack.media.logoUpload')}</p>
                          <p className="text-xs text-fg-muted mt-1">{t('publishModpack.media.logoSize')}</p>
                        </div>
                      )}
                    </div>
                  </div>
                  <div>
                    <label htmlFor={bannerInputId} className="block font-medium mb-2 text-fg-secondary">
                      {t('publishModpack.media.banner')} <span className="text-red-500">*</span>
                    </label>
                    <div
                      onDragOver={(e) => { e.preventDefault(); setIsDraggingBanner(true); }}
                      onDragLeave={(e) => { e.preventDefault(); setIsDraggingBanner(false); }}
                      onDrop={(e) => {
                        e.preventDefault();
                        setIsDraggingBanner(false);
                        const files = Array.from(e.dataTransfer.files).filter(f => f.type.startsWith('image/'));
                        if (files.length > 0) {
                          setBannerFile(files[0]);
                        }
                      }}
                      className={`border-2 border-dashed rounded-lg p-4 text-center transition-colors cursor-pointer relative group h-48 flex flex-col items-center justify-center ${isDraggingBanner
                        ? 'border-blue-500 bg-blue-900/20'
                        : 'border-line-strong hover:bg-surface-raised/50'
                        }`}
                    >
                      <input
                        id={bannerInputId}
                        type="file"
                        accept="image/*"
                        onChange={(e) => setBannerFile(e.target.files?.[0] || null)}
                        className="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                      />
                      {bannerFile ? (
                        <div className="relative z-10 w-full h-full flex flex-col items-center justify-center">
                          <img
                            src={URL.createObjectURL(bannerFile)}
                            alt={t('publishModpack.media.bannerPreview')}
                            className="w-full h-24 object-cover mb-2 rounded-lg"
                          />
                          <p className="text-sm font-medium text-fg truncate max-w-full px-2">{bannerFile.name}</p>
                          <p className="text-xs text-fg-muted">{(bannerFile.size / 1024).toFixed(1)} KB</p>
                        </div>
                      ) : (
                        <div className="py-2">
                          <ImageIcon className="w-10 h-10 text-fg-muted mx-auto mb-2" />
                          <p className="text-sm text-fg-muted">{t('publishModpack.media.bannerUpload')}</p>
                          <p className="text-xs text-fg-muted mt-1">{t('publishModpack.media.bannerSize')}</p>
                        </div>
                      )}
                    </div>
                  </div>
                </div>

                <div className="mt-8">
                  <label htmlFor={screenshotsInputId} className="block font-medium mb-2 text-fg-secondary">
                    {t('publishModpack.media.screenshots')} {t('publishModpack.media.screenshotsOptional')}
                  </label>
                  <div
                    onDragOver={(e) => { e.preventDefault(); setIsDraggingScreenshots(true); }}
                    onDragLeave={(e) => { e.preventDefault(); setIsDraggingScreenshots(false); }}
                    onDrop={(e) => {
                      e.preventDefault();
                      setIsDraggingScreenshots(false);
                      const files = Array.from(e.dataTransfer.files).filter(f => f.type.startsWith('image/'));
                      if (files.length > 0) {
                        setScreenshotFiles(prev => [...prev, ...files].slice(0, 6));
                      }
                    }}
                    className={`border-2 border-dashed rounded-lg p-6 text-center transition-colors cursor-pointer relative ${isDraggingScreenshots
                      ? 'border-blue-500 bg-blue-900/20'
                      : 'border-line-strong hover:bg-surface-raised/50'
                      }`}
                  >
                    <input
                      id={screenshotsInputId}
                      type="file"
                      accept="image/*"
                      multiple
                      onChange={(e) => {
                        const newFiles = Array.from(e.target.files || []);
                        setScreenshotFiles(prev => [...prev, ...newFiles].slice(0, 6));
                        e.target.value = '';
                      }}
                      className="absolute inset-0 w-full h-full opacity-0 cursor-pointer"
                      disabled={screenshotFiles.length >= 6}
                    />
                    <div className="py-4">
                      <ImageIcon className="w-10 h-10 text-fg-muted mx-auto mb-2" />
                      <p className="text-sm text-fg-muted">
                        {screenshotFiles.length >= 6 ? t('publishModpack.media.screenshotMax') : t('publishModpack.media.screenshotUpload')}
                      </p>
                      <p className="text-xs text-fg-muted mt-1">{t('publishModpack.media.screenshotHelper')}</p>
                    </div>
                  </div>
                  {screenshotFiles.length > 0 && (
                    <div className="mt-4 grid grid-cols-2 md:grid-cols-4 gap-4">
                      {screenshotFiles.map((file, index) => (
                        <div key={index} className="relative group">
                          <img
                            src={URL.createObjectURL(file)}
                            alt={t('modpacks.screenshots') + ` ${index + 1}`}
                            className="w-full h-24 object-cover rounded-lg border border-line"
                          />
                          <button
                            type="button"
                            onClick={() => setScreenshotFiles(prev => prev.filter((_, i) => i !== index))}
                            className="absolute top-1 right-1 p-1 bg-red-600 text-fg rounded-full opacity-0 group-hover:opacity-100 transition-opacity"
                          >
                            <X className="w-3 h-3" />
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>
          )}

        {/* Step 5: Review */}
        {
          ((userRole !== 'admin' && userRole !== 'partner' && currentStep === 5) ||
            ((userRole === 'admin' || userRole === 'partner') && currentStep === 6)) && (
            <div className="bg-surface rounded-lg p-6 shadow-md animate-fade-in">
              <h2 className="text-xl font-semibold mb-6 text-fg">
                {t('publishModpack.steps.review')}
              </h2>
              <div className="space-y-6">
                <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
                  <div>
                    <h3 className="text-sm font-medium text-fg-muted uppercase tracking-wider mb-2">{t('publishModpack.review.basicInfo')}</h3>
                    <div className="bg-surface-raised/50 rounded-lg p-4 space-y-2">
                      <p><span className="font-medium">{t('publishModpack.review.labels.name')}</span> {formData.name[currentLang]}</p>
                      <p><span className="font-medium">{t('publishModpack.review.labels.version')}</span> {formData.version}</p>
                      <p><span className="font-medium">{t('publishModpack.review.labels.minecraft')}</span> {formData.minecraftVersion}</p>
                      <p><span className="font-medium">{t('publishModpack.review.labels.modloader')}</span> {formData.modloader} {formData.modloaderVersion}</p>
                    </div>
                  </div>
                  <div>
                    <h3 className="text-sm font-medium text-fg-muted uppercase tracking-wider mb-2">{t('publishModpack.review.files')}</h3>
                    <div className="bg-surface-raised/50 rounded-lg p-4 space-y-2">
                      <p className="flex items-center gap-2">
                        <FileArchive className="w-4 h-4" />
                        {zipFile?.name || t('publishModpack.review.noZip')}
                      </p>
                      <p className="flex items-center gap-2">
                        <ImageIcon className="w-4 h-4" />
                        {t('publishModpack.review.labels.logo')} {logoFile ? t('publishModpack.review.values.uploaded') : t('publishModpack.review.values.none')}
                      </p>
                      <p className="flex items-center gap-2">
                        <ImageIcon className="w-4 h-4" />
                        {t('publishModpack.review.labels.banner')} {bannerFile ? t('publishModpack.review.values.uploaded') : t('publishModpack.review.values.none')}
                      </p>
                      <p className="flex items-center gap-2">
                        <ImageIcon className="w-4 h-4" />
                        {t('publishModpack.review.labels.screenshots')} {screenshotFiles.length}
                      </p>
                    </div>
                  </div>
                </div>
                <div>
                  <h3 className="text-sm font-medium text-fg-muted uppercase tracking-wider mb-2">{t('publishModpack.review.description')}</h3>
                  <div className="bg-surface-raised/50 rounded-lg p-4">
                    <p className="line-clamp-3 text-fg-secondary">{formData.description[currentLang] || t('publishModpack.review.noDescription')}</p>
                  </div>
                </div>
                <div>
                  <h3 className="text-sm font-medium text-fg-muted uppercase tracking-wider mb-2">{t('publishModpack.review.features')}</h3>
                  <div className="bg-surface-raised/50 rounded-lg p-4">
                    {formData.features.length > 0 ? (
                      <ul className="list-disc list-inside">
                        {formData.features.map((f, i) => (
                          <li key={i}>
                            <span className="font-medium">{f.title[currentLang]}</span>
                            {f.title[currentLang !== 'en' ? 'en' : 'es'] && <span className="text-fg-muted text-sm ml-2">({f.title[currentLang !== 'en' ? 'en' : 'es']})</span>}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="text-fg-muted italic">{t('publishModpack.review.noFeatures')}</p>
                    )}
                  </div>
                </div>
              </div>
            </div>
          )}

        <div className="sticky bottom-0 z-sticky -mx-4 mt-8 flex justify-between border-t border-line bg-app/95 px-4 py-4 backdrop-blur lg:-mx-6 lg:px-6 xl:mx-0 xl:px-0">
          <button
            type="button"
            onClick={currentStep === 1 ? handleClose : prevStep}
            className="px-6 py-3 bg-surface-raised text-fg-secondary rounded-lg hover:bg-surface-hover font-medium transition-colors flex items-center gap-2"
            disabled={isUploading}
          >
            {currentStep === 1 ? t('publishModpack.buttons.cancel') : (
              <>
                <ChevronLeft className="w-4 h-4" />
                {t('publishModpack.buttons.back')}
              </>
            )}
          </button>
          {currentStep < effectiveSteps.length ? (
            <button
              type="button"
              onClick={nextStep}
              className="px-6 py-3 bg-blue-600 text-fg rounded-lg hover:bg-blue-700 font-medium transition-colors flex items-center gap-2"
            >
              {t('publishModpack.buttons.nextStep')}
              <ChevronRight className="w-4 h-4" />
            </button>
          ) : (
            <button
              type="button"
              onClick={handleSubmit}
              disabled={isUploading}
              className="px-8 py-3 bg-green-600 text-fg rounded-lg hover:bg-green-700 disabled:opacity-50 disabled:cursor-not-allowed font-medium transition-colors flex items-center gap-2 shadow-lg shadow-green-500/30"
            >
              {isUploading ? (
                <>
                  <RefreshCw className="w-4 h-4 animate-spin" />
                  {t('publishModpack.buttons.publishProgress', { progress: Math.round(uploadProgress) })}
                </>
              ) : (
                <>
                  <Check className="w-4 h-4" />
                  {t('publishModpack.buttons.publish')}
                </>
              )}
            </button>
          )}
        </div>
      </form>

      {/* Validation Dialog */}
      {
        validationData && (
          <ModpackValidationDialog
            isOpen={showValidationDialog}
            onClose={() => {
              setShowValidationDialog(false);
              setZipFile(null);
              resetValidation();
              if (fileInputRef.current) {
                fileInputRef.current.value = '';
              }
            }}
            onContinue={(uploadedFiles) => {
              setShowValidationDialog(false);
              if (uploadedFiles && uploadedFiles.size > 0) {
                setPendingUploadedFiles(uploadedFiles);
                setShowDownloadDialog(true);
              }
            }}
            modpackName={validationData.modpackName}
            modsWithoutUrl={validationData.modsWithoutUrl}
            modsInOverrides={validationData.modsInOverrides}
          />
        )
      }

      {/* Download Updated Modpack Confirmation Dialog */}
      <ConfirmDialog
        isOpen={showDownloadDialog && !isDownloadingZip}
        onClose={() => {
          setShowDownloadDialog(false);
          handleSkipDownload();
        }}
        onConfirm={() => {
          setShowDownloadDialog(false);
          handleSkipDownload();
        }}
        onCancel={async () => {
          setShowDownloadDialog(false);
          await handleDownloadUpdatedZip();
        }}
        title={t('publishModpack.dialogs.downloadTitle')}
        message={t('publishModpack.dialogs.downloadMessage', { count: pendingUploadedFiles?.size || 0 })}
        confirmText={t('publishModpack.dialogs.skipButton')}
        cancelText={t('publishModpack.dialogs.downloadButton')}
        variant="info"
      />

      {/* Downloading ZIP Modal - Blocking */}
      {
        isDownloadingZip && createPortal(
          <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/60 backdrop-blur-sm">
            <div className="relative w-full max-w-md bg-app border border-line rounded-2xl shadow-2xl p-8 text-center">
              <div className="flex flex-col items-center gap-4">
                <div className="animate-spin rounded-full h-16 w-16 border-4 border-blue-600 border-t-transparent"></div>
                <h2 className="text-xl font-semibold text-fg">
                  {t('publishModpack.dialogs.downloadingTitle')}
                </h2>
                <p className="text-fg-muted text-sm">
                  {t('publishModpack.dialogs.downloadingMessage')}
                </p>

                {/* Progress Bar */}
                <div className="w-full mt-4">
                  <div className="flex justify-between mb-2">
                    <span className="text-xs font-medium text-fg-secondary">{downloadProgress}%</span>
                  </div>
                  <div className="w-full bg-surface-raised rounded-full h-2 overflow-hidden">
                    <div
                      className="bg-gradient-to-r from-blue-500 to-blue-600 h-2 rounded-full transition-all duration-300"
                      style={{ width: `${downloadProgress}%` }}
                    />
                  </div>
                </div>

                <p className="text-xs text-fg-muted mt-3">
                  {t('publishModpack.dialogs.downloadingNote')}
                </p>
              </div>
            </div>
          </div>,
          document.body
        )
      }

        </div>

        <aside className="hidden xl:block">
          <div className="sticky top-6">
            <PublishPreviewCard
              name={formData.name[currentLang] || formData.name.en || formData.name.es}
              shortDescription={formData.shortDescription[currentLang] || formData.shortDescription.en || formData.shortDescription.es}
              minecraftVersion={formData.minecraftVersion}
              modloader={formData.modloader}
              modloaderVersion={formData.modloaderVersion}
              logoFile={logoFile}
              bannerFile={bannerFile}
            />
          </div>
        </aside>
      </div>
    </div>
  );
}

export default PublishModpackForm;
