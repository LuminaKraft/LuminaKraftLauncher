import React, { useState } from 'react';
import toast from 'react-hot-toast';
import { useTranslation } from 'react-i18next';
import { User as UserIcon, Pencil, X, Check } from 'lucide-react';
import type { User } from '@supabase/supabase-js';
import type { DiscordAccount } from '../../types/launcher';
import { supabase, updateUser } from '../../services/supabaseClient';

interface ProfileEditorProps {
  luminaKraftUser: User;
  discordAccount: DiscordAccount | null;
  onUpdate: () => void;
}

const ProfileEditor: React.FC<ProfileEditorProps> = ({ luminaKraftUser, discordAccount, onUpdate }) => {
  const { t } = useTranslation();
  const [displayName, setDisplayName] = useState(luminaKraftUser.user_metadata?.display_name || '');
  const [isEditing, setIsEditing] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [tempDisplayName, setTempDisplayName] = useState(displayName);

  // Sync state with prop changes (e.g. silent background updates)
  React.useEffect(() => {
    const newName = luminaKraftUser.user_metadata?.display_name;
    if (newName && newName !== displayName) {
      setDisplayName(newName);
    }
  }, [luminaKraftUser]);

  const handleStartEdit = () => {
    setTempDisplayName(displayName);
    setIsEditing(true);
  };

  const handleCancelEdit = () => {
    setTempDisplayName(displayName);
    setIsEditing(false);
  };

  const handleUpdateDisplayName = async () => {
    if (!tempDisplayName.trim()) {
      toast.error(t('validation.displayNameEmpty'));
      return;
    }

    setIsSaving(true);

    try {
      // 1. Update Supabase Auth User (metadata)
      const { error } = await supabase.auth.updateUser({
        data: { display_name: tempDisplayName }
      });

      if (error) throw error;

      // 2. Update Public User Table (DB)
      try {
        await updateUser(luminaKraftUser.id, { display_name: tempDisplayName });
      } catch (dbError) {
        console.error('Failed to update public user profile:', dbError);
        // Don't block UI if only DB sync fails but Auth succeeded
      }

      setDisplayName(tempDisplayName);
      setIsEditing(false); // Update local state immediately
      onUpdate(); // Notify parent

      toast.success(t('settings.profileUpdated'));
    } catch (error) {
      console.error('Error updating display name:', error);
      toast.error(t('errors.failedUpdateDisplay'));
    } finally {
      setIsSaving(false);
    }
  };

  const getProfilePicture = () => {
    if (luminaKraftUser.user_metadata?.avatar_url) {
      return luminaKraftUser.user_metadata.avatar_url;
    }

    if (discordAccount?.avatar) {
      return `https://cdn.discordapp.com/avatars/${discordAccount.id}/${discordAccount.avatar}.webp`;
    }

    return null;
  };

  const profilePic = getProfilePicture();

  return (
    <div className="flex items-center space-x-4 mb-6 p-4 bg-dark-700/50 rounded-lg border border-dark-600">
      {/* Avatar */}
      <div className="relative flex-shrink-0">
        {profilePic ? (
          <img
            src={profilePic}
            alt={t('settings.profileImageAlt')}
            className="w-16 h-16 rounded-full object-cover border-2 border-lumina-600/50 shadow-lg"
          />
        ) : (
          <div className="w-16 h-16 bg-dark-700 rounded-full flex items-center justify-center border-2 border-dark-500">
            <UserIcon className="w-8 h-8 text-dark-400" />
          </div>
        )}
      </div>

      {/* Info & Edit */}
      <div className="flex-1 min-w-0">
        <p className="text-xs text-gray-400 uppercase font-bold tracking-wider mb-1">
          {t('settings.displayName')}
        </p>

        {isEditing ? (
          <div className="flex items-center space-x-2">
            <input
              type="text"
              value={tempDisplayName}
              onChange={(e) => setTempDisplayName(e.target.value)}
              disabled={isSaving}
              className="flex-1 px-3 py-1 bg-dark-800 border border-lumina-500 rounded focus:outline-none text-white text-sm disabled:opacity-50"
              placeholder={t('settings.displayNamePlaceholder')}
              aria-label={t('settings.displayNamePlaceholder')}
              autoFocus
            />
            <button
              onClick={handleUpdateDisplayName}
              disabled={isSaving}
              className="p-1.5 bg-green-600/20 text-green-400 rounded hover:bg-green-600/30 disabled:opacity-50 disabled:cursor-not-allowed"
            >
              {isSaving ? (
                <div className="w-4 h-4 border-2 border-current border-t-transparent rounded-full animate-spin"></div>
              ) : (
                <Check size={16} />
              )}
            </button>
            <button
              onClick={handleCancelEdit}
              disabled={isSaving}
              className="p-1.5 bg-red-600/20 text-red-400 rounded hover:bg-red-600/30 disabled:opacity-50 disabled:cursor-not-allowed"
            >
              <X size={16} />
            </button>
          </div>
        ) : (
          <div className="flex items-center space-x-2 group">
            <h3 className="text-xl font-bold text-white truncate">{displayName || 'User'}</h3>
            <button
              onClick={handleStartEdit}
              className="p-1.5 text-gray-500 hover:text-lumina-400 opacity-0 group-hover:opacity-100 transition-opacity"
              type="button"
              title={t('common.edit')}
              aria-label={t('common.edit')}
            >
              <Pencil size={14} />
            </button>
          </div>
        )}

        <p className="text-sm text-gray-500 mt-1 truncate">{luminaKraftUser.email}</p>
      </div>
    </div>
  );
};

export default ProfileEditor;
