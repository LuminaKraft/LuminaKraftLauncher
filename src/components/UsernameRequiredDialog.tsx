import React, { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { User, Check } from 'lucide-react';
import { useLauncher } from '../contexts/LauncherContext';
import { Modal } from './Common/Modal';
import { Button } from './Common/Button';

export const UsernameRequiredDialog: React.FC = () => {
    const { t } = useTranslation();
    const { updateUserSettings, setShowUsernameDialog } = useLauncher();
    const [username, setUsername] = useState('');
    const [error, setError] = useState('');
    const inputRef = useRef<HTMLInputElement>(null);

    const handleSubmit = async (e: React.FormEvent) => {
        e.preventDefault();
        if (!username.trim()) {
            setError(t('auth.usernameRequired'));
            return;
        }
        if (username.length < 3) {
            setError(t('auth.usernameTooShort'));
            return;
        }

        try {
            await updateUserSettings({ username: username.trim() });
            setShowUsernameDialog(false);
        } catch (err) {
            console.error('Failed to update username:', err);
            setError(t('common.error'));
        }
    };

    return (
        <Modal open onClose={() => {}} dismiss="none" title={t('auth.chooseUsername')} size="sm" initialFocus={inputRef}>
            <div className="text-center mb-6">
                <div className="w-16 h-16 bg-lumina-500/10 rounded-full flex items-center justify-center mx-auto mb-4">
                    <User className="w-8 h-8 text-accent" aria-hidden="true" />
                </div>
                <p className="text-fg-secondary">
                    {t('auth.usernameRequiredMessage')}
                </p>
            </div>

            <form onSubmit={handleSubmit} className="space-y-4">
                <div>
                    <input
                        ref={inputRef}
                        type="text"
                        value={username}
                        onChange={(e) => {
                            setUsername(e.target.value);
                            setError('');
                        }}
                        placeholder={t('auth.usernamePlaceholder')}
                        aria-label={t('auth.usernamePlaceholder')}
                        aria-invalid={error ? true : undefined}
                        className="w-full bg-app border border-line-strong rounded-xl px-4 py-3 text-fg placeholder-fg-muted transition-all"
                    />
                    {error && (
                        <p role="alert" className="text-danger text-sm mt-2 ml-1">{error}</p>
                    )}
                </div>

                <Button type="submit" icon={Check} fullWidth disabled={!username.trim()}>
                    {t('app.continue')}
                </Button>
            </form>
        </Modal>
    );
};
