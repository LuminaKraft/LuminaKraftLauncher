import { useState, useEffect, useRef } from 'react';
import { RemoteImage } from '../Common/RemoteImage';
import { CATALOG_UPDATED_EVENT } from '../../services/catalogEvents';
import { useTranslation } from 'react-i18next';
import toast from 'react-hot-toast';
import { Plus, Edit, Trash2, Eye, EyeOff, Download, Cloud, Lock, RefreshCw } from 'lucide-react';
import ModpackManagementService from '../../services/modpackManagementService';
import AuthService from '../../services/authService';
import { ConfirmDialog } from '../Common/ConfirmDialog';
import { LoadingModal } from '../Common/LoadingModal';
import { SkeletonGrid } from '../Common/SkeletonCard';
import { supabase } from '../../services/supabaseClient';
import { openExternal, DISCORD_INVITE_URL } from '../../utils/openExternal';
import { createSerialQueue } from '../../utils/serialQueue';

interface Modpack {
  id: string;
  slug: string;
  category: string;
  name_i18n: Record<string, string>;
  version: string;
  minecraft_version: string;
  modloader: string;
  upload_status: string;
  is_active: boolean;
  is_coming_soon?: boolean;
  logo_url: string | null;
  created_at: string;
  updated_at: string;
  downloads?: number;
  author_id?: string;
  partner_id?: string;
}

interface PublishedModpacksPageProps {
  onNavigate?: (_section: string, _modpackId?: string) => void;
}

export function PublishedModpacksPage({ onNavigate }: PublishedModpacksPageProps) {
  const { t, i18n } = useTranslation();
  const service = ModpackManagementService.getInstance();
  const authService = AuthService.getInstance();

  const [modpacks, setModpacks] = useState<Modpack[]>([]);
  const [loading, setLoading] = useState(true);
  const [canManage, setCanManage] = useState(false);
  const [partnerName, setPartnerName] = useState<string | null>(null);
  const [showDeleteDialog, setShowDeleteDialog] = useState(false);
  const [selectedModpack, setSelectedModpack] = useState<Modpack | null>(null);
  const [isLinkingDiscord, setIsLinkingDiscord] = useState(false);
  const [hasDiscord, setHasDiscord] = useState(false);
  const [isDiscordMember, setIsDiscordMember] = useState(false);
  const [userRole, setUserRole] = useState<'admin' | 'partner' | 'user' | null>(null);
  const [userId, setUserId] = useState<string | null>(null);
  const [userPartnerId, setUserPartnerId] = useState<string | null>(null);

  // Requests for one modpack go out in click order; `confirmedActive` is what the
  // server last confirmed for each card, which a refused request falls back to
  const queue = useRef(createSerialQueue()).current;
  const confirmedActive = useRef(new Map<string, boolean>());

  const handleOpenUrl = async (url: string) => {
    try {
      await openExternal(url);
    } catch (error) {
      console.error('Failed to open URL:', error);
    }
  };

  useEffect(() => {
    loadData();

    // Listen for profile updates (after Discord linking)
    const handleProfileUpdate = () => {
      setIsLinkingDiscord(false);
      AuthService.getInstance().clearPermissionCache();
      ModpackManagementService.getInstance().clearCache();
      loadData(); // Refresh page data
    };

    window.addEventListener('luminakraft:profile-updated', handleProfileUpdate);

    // Also listen for auth state changes from Supabase
    let cleanup: (() => void) | undefined;
    (async () => {
      const { data: { subscription } } = supabase.auth.onAuthStateChange(
        async (event, session) => {
          if (event === 'SIGNED_IN' || event === 'USER_UPDATED' || event === 'SIGNED_OUT') {
            setIsLinkingDiscord(false);
            AuthService.getInstance().clearPermissionCache();
            ModpackManagementService.getInstance().clearCache();
            
            if (event === 'SIGNED_OUT' || !session) {
              setCanManage(false);
              setModpacks([]);
              setUserRole(null);
              setPartnerName(null);
              setHasDiscord(false);
              setIsDiscordMember(false);
              setUserId(null);
              setUserPartnerId(null);
            } else {
              loadData();
            }
          }
        }
      );
      cleanup = () => subscription.unsubscribe();
    })();

    return () => {
      window.removeEventListener('luminakraft:profile-updated', handleProfileUpdate);
      cleanup?.();
    };
  }, []);

  // Someone changed the catalog: reload behind the list, without the skeleton
  useEffect(() => {
    const reload = () => {
      if (!queue.isBusy()) loadData(true);
    };
    window.addEventListener(CATALOG_UPDATED_EVENT, reload);
    return () => window.removeEventListener(CATALOG_UPDATED_EVENT, reload);
  }, []);

  const loadData = async (silent = false) => {
    try {
      if (!silent) setLoading(true);

      // Fetch independent data sources in parallel for faster loading
      // canManageModpacks() and getDiscordAccount() are both cached at service level
      const [permissionResult, discordResult] = await Promise.all([
        service.canManageModpacks(),
        authService.getDiscordAccount()
      ]);

      // Set permission state
      const { canManage: hasPermission, role, partnerName } = permissionResult;
      setCanManage(hasPermission);
      setUserRole(role);
      setPartnerName(partnerName || null);

      // Set Discord state
      setHasDiscord(!!discordResult);
      setIsDiscordMember(discordResult?.isMember || false);

      // Fetch user ID and partner ID (needed for delete permissions)
      // This could be parallelized too, but we need auth first to get the ID
      const { data: { user: authUser } } = await supabase.auth.getUser();
      if (authUser) {
        setUserId(authUser.id);

        // Get user's partner_id from users table
        const { data: userData } = await supabase
          .from('users')
          .select('partner_id')
          .eq('id', authUser.id)
          .single();

        if (userData) {
          setUserPartnerId((userData as { partner_id: string | null }).partner_id || null);
        }
      }

      // Load user's modpacks only if authenticated (cached at service level)
      if (hasPermission) {
        const userModpacks = await service.getUserModpacks();
        // A switch clicked while this was loading owns the card until it settles
        if (silent && queue.isBusy()) return;
        confirmedActive.current.clear();
        setModpacks(userModpacks);
      }
    } catch (error) {
      console.error('Error loading modpacks:', error);
      if (!silent) toast.error(t('publishedModpacks.toast.loadFailed'));
    } finally {
      setLoading(false);
    }
  };

  const handleToggleActive = (modpackId: string, currentState: boolean) => {
    // Optimistic: flip the card now. Two quick clicks queue two requests, so a
    // refusal must restore what the server holds, not what this click started from
    if (!confirmedActive.current.has(modpackId)) confirmedActive.current.set(modpackId, currentState);
    const target = !currentState;
    const setActive = (value: boolean) =>
      setModpacks(prev => prev.map(m => (m.id === modpackId ? { ...m, is_active: value } : m)));
    setActive(target);

    return queue.run(modpackId, async (isLast) => {
      try {
        // syncDiscordRoles reports failure by returning false, never by throwing
        await authService.ensureRolesFresh();

        const { success, error } = await service.updateModpack(modpackId, { isActive: target });

        if (success) {
          confirmedActive.current.set(modpackId, target);
        } else {
          toast.error(t('publishedModpacks.toast.updateError', { error }));
        }
      } catch (error) {
        console.error('Error toggling modpack status:', error);
        toast.error(t('publishedModpacks.toast.updateFailed'));
      }
      // Only the last queued click settles the card; earlier ones would flash a state already moved past
      if (isLast()) setActive(confirmedActive.current.get(modpackId) ?? currentState);
    });
  };

  const handleDelete = (modpack: Modpack) => {
    setSelectedModpack(modpack);
    setShowDeleteDialog(true);
  };

  const handleDeleteConfirm = async () => {
    if (!selectedModpack) return;

    // Optimistic: remove the card now and put it back (only it) if the delete fails
    const removed = selectedModpack;
    const targetId = removed.id;
    const putBack = () =>
      setModpacks(prev => (prev.some(m => m.id === targetId)
        ? prev
        : [{ ...removed, is_active: confirmedActive.current.get(targetId) ?? removed.is_active }, ...prev]));
    setModpacks(prev => prev.filter(m => m.id !== targetId));

    // Behind any hide/show still in flight for this card, so it cannot land after the delete
    await queue.run(targetId, async () => {
      try {
        await authService.ensureRolesFresh();

        const { success, error, hidden, unconfirmed } = await service.deleteModpack(targetId);

        if (!success) {
          putBack();
          if (hidden) toast.error(t('errors.deleteLeftHidden'), { duration: 15000 });
          else toast.error(unconfirmed ? t('errors.saveUnconfirmed') : t('publishedModpacks.toast.deleteError', { error }));
        }
      } catch (error) {
        console.error('Error deleting modpack:', error);
        putBack();
        toast.error(t('publishedModpacks.toast.deleteFailed'));
      }
    });
    setSelectedModpack(null);
  };

  const getTranslatedName = (nameI18n: Record<string, string>) => {
    const lang = i18n.language;
    return nameI18n[lang] || nameI18n['en'] || 'Unnamed Modpack';
  };

  const canDeleteModpack = (modpack: Modpack): boolean => {
    // Owner can always delete their own modpack
    if (modpack.author_id === userId) {
      return true;
    }

    // Admin can delete any modpack
    if (userRole === 'admin') {
      return true;
    }

    // Partners can delete modpacks from the same partner
    if (modpack.category === 'partner' && modpack.partner_id && userPartnerId && modpack.partner_id === userPartnerId) {
      return true;
    }

    return false;
  };

  const getStatusBadge = (status: string) => {
    // Don't show badge for completed status (it's the normal state)
    if (status === 'completed') {
      return null;
    }

    const statusColors: Record<string, string> = {
      pending: 'bg-yellow-900 text-yellow-200',
      uploading: 'bg-blue-900 text-blue-200',
      processing: 'bg-purple-900 text-purple-200',
      failed: 'bg-red-900 text-red-200',
    };

    const statusKey = `publishedModpacks.uploadStatus.${status}` as const;
    return (
      <span className={`px-2 py-1 rounded-full text-xs font-medium ${statusColors[status] || statusColors.pending}`}>
        {t(statusKey)}
      </span>
    );
  };

  const getComingSoonBadge = () => {
    return (
      <span className='px-2 py-1 rounded-full text-xs font-medium bg-orange-100 text-orange-800 bg-orange-900 text-orange-200'>
        {t('publishedModpacks.comingSoon')}
      </span>
    );
  };

  const getCategoryBadge = (category: string) => {
    const categoryColors: Record<string, string> = {
      official: 'bg-purple-900 text-purple-200',
      partner: 'bg-blue-900 text-blue-200',
      community: 'bg-green-900 text-green-200',
    };

    const categoryKey = `modpacks.category.${category}` as const;
    return (
      <span className={`px-2 py-1 rounded-full text-xs font-medium ${categoryColors[category] || categoryColors.community}`}>
        {t(categoryKey)}
      </span>
    );
  };

  if (loading) {
    return (
      <div className="max-w-7xl mx-auto p-6">
        {/* Header skeleton */}
        <div className="mb-6">
          <div className="flex justify-between items-center mb-8">
            <div>
              <div className="h-8 w-48 bg-surface-raised rounded animate-pulse mb-2" />
              <div className="h-4 w-64 bg-surface-raised rounded animate-pulse" />
            </div>
            <div className="h-12 w-40 bg-surface-raised rounded-lg animate-pulse" />
          </div>
        </div>
        {/* Content skeleton grid */}
        <SkeletonGrid count={6} />
      </div>
    );
  }

  // Show authentication/permission screens for users who can't manage modpacks
  if (!canManage) {
    // Case 1: User has Discord but is NOT a member of the server
    if (hasDiscord && !isDiscordMember) {
      return (
        <div className="max-w-4xl mx-auto p-6">
          <div className="bg-surface rounded-lg shadow-lg p-12 text-center">
            {/* Icon */}
            <div className="relative inline-flex items-center justify-center mb-6">
              <Cloud className="w-20 h-20 text-accent" />
              <div className="absolute -bottom-1 -right-1 bg-yellow-500 rounded-full p-2">
                <Lock className="w-6 h-6 text-fg" />
              </div>
            </div>

            {/* Title */}
            <h1 className="text-3xl font-bold text-fg mb-4">
              {t('publishedModpacks.auth.joinServer.title')}
            </h1>

            {/* Description */}
            <div className="bg-yellow-900/20 border border-yellow-800 rounded-lg p-6 mb-6 max-w-2xl mx-auto">
              <div className="text-left">
                <p className="text-yellow-200 mb-3">
                  {t('publishedModpacks.auth.joinServer.description')}
                </p>
                <p className="text-yellow-200">
                  {t('publishedModpacks.auth.joinServer.descriptionCta')}
                </p>
              </div>
            </div>

            {/* Action Buttons */}
            <div className="flex flex-col sm:flex-row gap-4 justify-center mb-6">
              <button
                onClick={() => handleOpenUrl(DISCORD_INVITE_URL)}
                className="inline-flex items-center justify-center gap-3 px-8 py-4 bg-indigo-600 text-fg rounded-lg hover:bg-indigo-700 font-medium transition-colors text-lg shadow-lg hover:shadow-xl"
              >
                <svg className="w-6 h-6" viewBox="0 0 71 55" fill="currentColor">
                  <path d="M60.1045 4.8978C55.5792 2.8214 50.7265 1.2916 45.6527 0.41542C45.5603 0.39851 45.468 0.440769 45.4204 0.525289C44.7963 1.6353 44.105 3.0834 43.6209 4.2216C38.1637 3.4046 32.7345 3.4046 27.3892 4.2216C26.905 3.0581 26.1886 1.6353 25.5617 0.525289C25.5141 0.443589 25.4218 0.40133 25.3294 0.41542C20.2584 1.2888 15.4057 2.8186 10.8776 4.8978C10.8384 4.9147 10.8048 4.9429 10.7825 4.9795C1.57795 18.7309 -0.943561 32.1443 0.293408 45.3914C0.299005 45.4562 0.335386 45.5182 0.385761 45.5576C6.45866 50.0174 12.3413 52.7249 18.1147 54.5195C18.2071 54.5477 18.305 54.5139 18.3638 54.4378C19.7295 52.5728 20.9469 50.6063 21.9907 48.5383C22.0523 48.4172 21.9935 48.2735 21.8676 48.2256C19.9366 47.4931 18.0979 46.6 16.3292 45.5858C16.1893 45.5041 16.1781 45.304 16.3068 45.2082C16.679 44.9293 17.0513 44.6391 17.4067 44.3461C17.471 44.2926 17.5606 44.2813 17.6362 44.3151C29.2558 49.6202 41.8354 49.6202 53.3179 44.3151C53.3935 44.2785 53.4831 44.2898 53.5502 44.3433C53.9057 44.6363 54.2779 44.9293 54.6529 45.2082C54.7816 45.304 54.7732 45.5041 54.6333 45.5858C52.8646 46.6197 51.0259 47.4931 49.0921 48.2228C48.9662 48.2707 48.9102 48.4172 48.9718 48.5383C50.038 50.6034 51.2554 52.5699 52.5959 54.435C52.6519 54.5139 52.7526 54.5477 52.845 54.5195C58.6464 52.7249 64.529 50.0174 70.6019 45.5576C70.6551 45.5182 70.6887 45.459 70.6943 45.3942C72.1747 30.0791 68.2147 16.7757 60.1968 4.9823C60.1772 4.9429 60.1437 4.9147 60.1045 4.8978ZM23.7259 37.3253C20.2276 37.3253 17.3451 34.1136 17.3451 30.1693C17.3451 26.225 20.1717 23.0133 23.7259 23.0133C27.308 23.0133 30.1626 26.2532 30.1066 30.1693C30.1066 34.1136 27.28 37.3253 23.7259 37.3253ZM47.3178 37.3253C43.8196 37.3253 40.9371 34.1136 40.9371 30.1693C40.9371 26.225 43.7636 23.0133 47.3178 23.0133C50.9 23.0133 53.7545 26.2532 53.6986 30.1693C53.6986 34.1136 50.9 37.3253 47.3178 37.3253Z" />
                </svg>
                {t('publishedModpacks.auth.joinServer.button')}
              </button>

              <button
                onClick={async () => {
                  setIsLinkingDiscord(true);
                  try {
                    await authService.syncDiscordRoles();
                    await loadData();
                  } catch (error) {
                    console.error('Failed to sync Discord roles:', error);
                    toast.error(t('errors.failedRefreshStatus'));
                  } finally {
                    setIsLinkingDiscord(false);
                  }
                }}
                disabled={isLinkingDiscord}
                className="inline-flex items-center justify-center gap-2 px-6 py-4 bg-green-600 text-fg rounded-lg hover:bg-green-700 disabled:bg-green-500 disabled:cursor-not-allowed font-medium transition-colors text-lg shadow-lg hover:shadow-xl"
              >
                <RefreshCw className={`w-5 h-5 ${isLinkingDiscord ? 'animate-spin' : ''}`} />
                {t('publishedModpacks.auth.joinServer.refreshButton')}
              </button>
            </div>

            {/* Local Modpacks Alternative */}
            <div className="mt-8 pt-8 border-t border-line">
              <p className="text-fg-muted mb-3">
                {t('publishedModpacks.auth.localAlternative')}
              </p>
              <button
                onClick={() => onNavigate?.('my-modpacks')}
                className="text-accent hover:underline font-medium"
              >
                {t('publishedModpacks.auth.goToMyModpacks')}
              </button>
            </div>
          </div>
        </div>
      );
    }

    // Case 2: User has Discord, is a member, but is a regular user (not admin/partner)
    if (hasDiscord && isDiscordMember && userRole === 'user') {
      return (
        <div className="max-w-4xl mx-auto p-6">
          <div className="bg-surface rounded-lg shadow-lg p-12 text-center">
            {/* Icon */}
            <div className="relative inline-flex items-center justify-center mb-6">
              <Cloud className="w-20 h-20 text-accent" />
              <div className="absolute -bottom-1 -right-1 bg-blue-500 rounded-full p-2">
                <Lock className="w-6 h-6 text-fg" />
              </div>
            </div>

            {/* Title */}
            <h1 className="text-3xl font-bold text-fg mb-4">
              {t('publishedModpacks.auth.communityComingSoon.title')}
            </h1>

            {/* Description */}
            <div className="bg-blue-900/20 border border-blue-800 rounded-lg p-6 mb-6 max-w-2xl mx-auto">
              <div className="text-left">
                <p className="text-blue-200 mb-3">
                  {t('publishedModpacks.auth.communityComingSoon.description')}
                </p>
                <p className="text-blue-200" dangerouslySetInnerHTML={{ __html: t('publishedModpacks.auth.communityComingSoon.descriptionPartners') }} />
              </div>
            </div>

            {/* Local Modpacks Alternative */}
            <div className="mt-8 pt-8 border-t border-line">
              <p className="text-fg-muted mb-3">
                {t('publishedModpacks.auth.localAlternative')}
              </p>
              <button
                onClick={() => onNavigate?.('my-modpacks')}
                className="text-accent hover:underline font-medium"
              >
                {t('publishedModpacks.auth.goToMyModpacks')}
              </button>
            </div>
          </div>
        </div>
      );
    }

    // Case 3: User doesn't have Discord linked - show link Discord screen
    return (
      <>
        <div className="max-w-4xl mx-auto p-6">
          <div className="bg-surface rounded-lg shadow-lg p-12 text-center">
            {/* Icon */}
            <div className="relative inline-flex items-center justify-center mb-6">
              <Cloud className="w-20 h-20 text-accent" />
              <div className="absolute -bottom-1 -right-1 bg-yellow-500 rounded-full p-2">
                <Lock className="w-6 h-6 text-fg" />
              </div>
            </div>

            {/* Title */}
            <h1 className="text-3xl font-bold text-fg mb-4">
              {t('publishedModpacks.auth.title')}
            </h1>

            {/* Description */}
            <p className="text-lg text-fg-muted mb-6 max-w-2xl mx-auto">
              {t('publishedModpacks.auth.description')}
            </p>

            {/* Authentication Required Message */}
            <div className="bg-blue-900/20 border border-blue-800 rounded-lg p-6 mb-8 max-w-2xl mx-auto">
              <div className="flex items-start gap-4">
                <Lock className="w-6 h-6 text-accent mt-1 flex-shrink-0" />
                <div className="text-left">
                  <h3 className="font-semibold text-blue-100 mb-2 text-lg">
                    {t('publishedModpacks.auth.required')}
                  </h3>
                  <p className="text-blue-200 mb-4">
                    {t('publishedModpacks.auth.requiredDesc')}
                  </p>
                  <ul className="text-sm text-accent space-y-2">
                    <li className="flex items-center gap-2">
                      <div className="w-1.5 h-1.5 rounded-full bg-blue-500"></div>
                      {t('publishedModpacks.auth.benefits.publish')}
                    </li>
                    <li className="flex items-center gap-2">
                      <div className="w-1.5 h-1.5 rounded-full bg-blue-500"></div>
                      {t('publishedModpacks.auth.benefits.track')}
                    </li>
                    <li className="flex items-center gap-2">
                      <div className="w-1.5 h-1.5 rounded-full bg-blue-500"></div>
                      {t('publishedModpacks.auth.benefits.manage')}
                    </li>
                  </ul>
                </div>
              </div>
            </div>

            {/* Action Button */}
            <button
              onClick={async () => {
                setIsLinkingDiscord(true);
                const authService = AuthService.getInstance();
                await authService.linkDiscordAccount();
              }}
              className="px-8 py-4 bg-indigo-600 text-fg rounded-lg hover:bg-indigo-700 font-medium transition-colors text-lg inline-flex items-center gap-3 shadow-lg hover:shadow-xl"
            >
              <svg className="w-6 h-6" viewBox="0 0 71 55" fill="currentColor">
                <path d="M60.1045 4.8978C55.5792 2.8214 50.7265 1.2916 45.6527 0.41542C45.5603 0.39851 45.468 0.440769 45.4204 0.525289C44.7963 1.6353 44.105 3.0834 43.6209 4.2216C38.1637 3.4046 32.7345 3.4046 27.3892 4.2216C26.905 3.0581 26.1886 1.6353 25.5617 0.525289C25.5141 0.443589 25.4218 0.40133 25.3294 0.41542C20.2584 1.2888 15.4057 2.8186 10.8776 4.8978C10.8384 4.9147 10.8048 4.9429 10.7825 4.9795C1.57795 18.7309 -0.943561 32.1443 0.293408 45.3914C0.299005 45.4562 0.335386 45.5182 0.385761 45.5576C6.45866 50.0174 12.3413 52.7249 18.1147 54.5195C18.2071 54.5477 18.305 54.5139 18.3638 54.4378C19.7295 52.5728 20.9469 50.6063 21.9907 48.5383C22.0523 48.4172 21.9935 48.2735 21.8676 48.2256C19.9366 47.4931 18.0979 46.6 16.3292 45.5858C16.1893 45.5041 16.1781 45.304 16.3068 45.2082C16.679 44.9293 17.0513 44.6391 17.4067 44.3461C17.471 44.2926 17.5606 44.2813 17.6362 44.3151C29.2558 49.6202 41.8354 49.6202 53.3179 44.3151C53.3935 44.2785 53.4831 44.2898 53.5502 44.3433C53.9057 44.6363 54.2779 44.9293 54.6529 45.2082C54.7816 45.304 54.7732 45.5041 54.6333 45.5858C52.8646 46.6197 51.0259 47.4931 49.0921 48.2228C48.9662 48.2707 48.9102 48.4172 48.9718 48.5383C50.038 50.6034 51.2554 52.5699 52.5959 54.435C52.6519 54.5139 52.7526 54.5477 52.845 54.5195C58.6464 52.7249 64.529 50.0174 70.6019 45.5576C70.6551 45.5182 70.6887 45.459 70.6943 45.3942C72.1747 30.0791 68.2147 16.7757 60.1968 4.9823C60.1772 4.9429 60.1437 4.9147 60.1045 4.8978ZM23.7259 37.3253C20.2276 37.3253 17.3451 34.1136 17.3451 30.1693C17.3451 26.225 20.1717 23.0133 23.7259 23.0133C27.308 23.0133 30.1626 26.2532 30.1066 30.1693C30.1066 34.1136 27.28 37.3253 23.7259 37.3253ZM47.3178 37.3253C43.8196 37.3253 40.9371 34.1136 40.9371 30.1693C40.9371 26.225 43.7636 23.0133 47.3178 23.0133C50.9 23.0133 53.7545 26.2532 53.6986 30.1693C53.6986 34.1136 50.9 37.3253 47.3178 37.3253Z" />
              </svg>
              {t('publishedModpacks.auth.signIn')}
            </button>

            {/* Local Modpacks Alternative */}
            <div className="mt-8 pt-8 border-t border-line">
              <p className="text-fg-muted mb-3">
                {t('publishedModpacks.auth.localAlternative')}
              </p>
              <button
                onClick={() => onNavigate?.('my-modpacks')}
                className="text-accent hover:underline font-medium"
              >
                {t('publishedModpacks.auth.goToMyModpacks')}
              </button>
            </div>
          </div>
        </div>

        {/* Loading Modal for Discord Linking */}
        <LoadingModal
          isOpen={isLinkingDiscord}
          message={t('auth.authenticating')}
          submessage={t('auth.pleaseWaitAuth')}
        />
      </>
    );
  }

  return (
    <div className="mx-auto w-full max-w-7xl p-4 lg:p-6 2xl:max-w-[96rem]">
      {/* Header */}
      <div className="mb-6">
        <div className="flex flex-wrap justify-between items-center gap-4 mb-8">
          <div>
            <h1 className="text-2xl font-bold text-fg">
              {t('publishedModpacks.title')}
            </h1>
            <p className="mt-2 text-fg-muted">
              {t('publishedModpacks.subtitle')}
            </p>
            {partnerName && (
              <div className="mt-2 inline-flex items-center px-3 py-1 rounded-full bg-purple-900/30 text-purple-300 text-sm font-medium">
                <span>Partner: {partnerName}</span>
              </div>
            )}
          </div>
          {canManage && (
            <button
              onClick={() => onNavigate?.('publish-modpack')}
              className="flex items-center gap-2 px-6 py-3 bg-blue-600 hover:bg-blue-700 text-fg rounded-lg font-medium transition-colors"
            >
              <Plus className="w-5 h-5" />
              {t('publishedModpacks.publishNew')}
            </button>
          )}
        </div>
      </div>

      {/* Modpacks List */}
      {modpacks.length === 0 ? (
        <div className="bg-surface rounded-lg p-12 shadow-md text-center">
          <Cloud className="w-16 h-16 mx-auto mb-4 text-fg-muted" />
          <h2 className="text-xl font-semibold text-fg mb-2">
            {t('publishedModpacks.empty.title')}
          </h2>
          <p className="text-fg-muted mb-6">
            {t('publishedModpacks.empty.description')}
          </p>
          <button
            onClick={() => onNavigate?.('publish-modpack')}
            className="px-6 py-3 bg-blue-600 text-fg rounded-lg hover:bg-blue-700 font-medium transition-colors inline-block"
          >
            {t('publishedModpacks.empty.button')}
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(18rem,1fr))] gap-6">
          {modpacks.map((modpack) => (
            <div
              key={modpack.id}
              onClick={() => onNavigate?.('edit-modpack', modpack.id)}
              className="bg-surface rounded-lg shadow-md overflow-hidden hover:shadow-lg transition-all duration-200 cursor-pointer group relative border border-transparent hover:border-blue-500/50"
            >
              {/* Modpack Image */}
              <div className="h-48 bg-surface-raised relative">
                {modpack.logo_url ? (
                  <RemoteImage
                    src={modpack.logo_url}
                    alt={getTranslatedName(modpack.name_i18n)}
                    decoding="async"
                    className="w-full h-full object-cover"
                    fallback={
                      <div className="flex items-center justify-center h-full text-fg-muted">
                        <span className="text-4xl font-bold">
                          {getTranslatedName(modpack.name_i18n).charAt(0)}
                        </span>
                      </div>
                    }
                  />
                ) : (
                  <div className="flex items-center justify-center h-full text-fg-muted">
                    <span className="text-4xl font-bold">
                      {getTranslatedName(modpack.name_i18n).charAt(0)}
                    </span>
                  </div>
                )}

                {/* Active Status Indicator */}
                <div className="absolute top-2 right-2">
                  {modpack.is_active ? (
                    <div className="bg-green-500 text-fg px-2 py-1 rounded-full text-xs font-medium flex items-center gap-1">
                      <Eye className="w-3 h-3" />
                      {t('publishedModpacks.status.active')}
                    </div>
                  ) : (
                    <div className="bg-gray-500 text-fg px-2 py-1 rounded-full text-xs font-medium flex items-center gap-1">
                      <EyeOff className="w-3 h-3" />
                      {t('publishedModpacks.status.inactive')}
                    </div>
                  )}
                </div>

                {/* Edit Overlay */}
                <div className="absolute inset-0 bg-black/40 opacity-0 group-hover:opacity-100 transition-opacity duration-200 flex items-center justify-center backdrop-blur-[2px]">
                  <div className="bg-white/10 backdrop-blur-md border border-white/20 p-3 rounded-full transform scale-90 group-hover:scale-100 transition-transform duration-200">
                    <Edit className="w-8 h-8 text-fg" />
                  </div>
                </div>
              </div>

              {/* Modpack Info */}
              <div className="p-4">
                <div className="mb-2">
                  <div className="flex items-center gap-2 mb-2">
                    {modpack.category === 'partner' && partnerName && (
                      <span className="text-xs text-fg-muted font-medium">
                        by {partnerName}
                      </span>
                    )}
                  </div>
                  <h3 className="text-lg font-bold text-fg mb-1 line-clamp-1">
                    {modpack.name_i18n[i18n.language] || modpack.name_i18n['en']}
                  </h3>
                  <p className="text-sm text-fg-muted">
                    v{modpack.version} • {modpack.minecraft_version} • {modpack.modloader}
                  </p>
                </div>

                {/* Badges */}
                <div className="flex gap-2 mb-3">
                  {getCategoryBadge(modpack.category)}
                  {modpack.is_coming_soon && getComingSoonBadge()}
                  {getStatusBadge(modpack.upload_status)}
                </div>

                {/* Stats */}
                {modpack.downloads !== undefined && (
                  <div className="flex items-center gap-4 mb-4 text-sm text-fg-muted">
                    <div className="flex items-center gap-1">
                      <Download className="w-4 h-4" />
                      <span>{modpack.downloads || 0}</span>
                    </div>
                  </div>
                )}

                {/* Actions */}
                <div className="flex flex-col gap-2">
                  <div className="flex gap-2">
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        onNavigate?.('edit-modpack', modpack.id);
                      }}
                      className="flex-1 flex items-center justify-center gap-2 px-4 py-2 bg-blue-600 text-fg rounded-lg hover:bg-blue-700 transition-colors text-sm font-medium"
                    >
                      <Edit className="w-4 h-4" />
                      {t('publishedModpacks.actions.edit')}
                    </button>

                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        handleToggleActive(modpack.id, modpack.is_active);
                      }}
                      className={`flex-1 flex items-center justify-center gap-2 px-4 py-2 rounded-lg transition-colors text-sm font-medium ${modpack.is_active
                        ? 'bg-surface-hover text-fg hover:bg-surface-raised'
                        : 'bg-green-600 text-fg hover:bg-green-700'
                        }`}
                    >
                      {modpack.is_active ? (
                        <>
                          <EyeOff className="w-4 h-4" />
                          {t('publishedModpacks.actions.hide')}
                        </>
                      ) : (
                        <>
                          <Eye className="w-4 h-4" />
                          {t('publishedModpacks.actions.show')}
                        </>
                      )}
                    </button>
                  </div>

                  {canDeleteModpack(modpack) && (
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        handleDelete(modpack);
                      }}
                      className="w-full flex items-center justify-center gap-2 px-4 py-2 bg-red-600 text-fg rounded-lg hover:bg-red-700 transition-colors text-sm font-medium"
                    >
                      <Trash2 className="w-4 h-4" />
                      {t('publishedModpacks.actions.delete')}
                    </button>
                  )}
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Delete Modpack Confirmation Dialog */}
      <ConfirmDialog
        open={showDeleteDialog}
        onCancel={() => {
          setShowDeleteDialog(false);
          setSelectedModpack(null);
        }}
        onConfirm={() => {
          handleDeleteConfirm();
          setShowDeleteDialog(false);
          setSelectedModpack(null);
        }}
        title={t('publishedModpacks.deleteDialog.title')}
        message={t('publishedModpacks.deleteDialog.message', { name: selectedModpack ? getTranslatedName(selectedModpack.name_i18n) : '' })}
        confirmLabel={t('publishedModpacks.deleteDialog.confirm')}
        cancelLabel={t('publishedModpacks.deleteDialog.cancel')}
        variant="danger"
      />

      {/* Loading Modal for Discord Linking */}
      <LoadingModal
        isOpen={isLinkingDiscord}
        message={t('auth.authenticating')}
        submessage={t('auth.pleaseWaitAuth')}
      />
    </div>
  );
}

export default PublishedModpacksPage;
