import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { KnownErrorModal } from '../KnownErrorModal';
import type { KnownError } from '../../utils/knownErrors';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));
vi.mock('../Common/ShareLogButton', () => ({ ShareLogButton: () => null }));
vi.mock('../../services/launcherService', () => ({ default: { getInstance: () => ({}) } }));

const jvmError = {
  id: 'crash_jvm_args',
  patterns: ['^crash_cause:jvm_args$'],
  canRetry: false,
  isAutoRetryable: false,
  en: { title: 'Java Profile Not Compatible', solution: 'Set it to Off' },
  es: { title: 'Perfil de Java No Compatible', solution: 'Ponlo en Desactivado' },
} as unknown as KnownError;

describe('KnownErrorModal extra action', () => {
  it('shows no extra button unless one is given', () => {
    render(<KnownErrorModal isOpen onClose={vi.fn()} knownError={jvmError} />);
    expect(screen.queryByText('Back to Off')).not.toBeInTheDocument();
  });

  it('runs the extra action and closes the dialog', () => {
    const onClose = vi.fn();
    const onClick = vi.fn();
    render(
      <KnownErrorModal
        isOpen
        onClose={onClose}
        knownError={jvmError}
        extraAction={{ label: 'Back to Off', onClick }}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: /Back to Off/ }));
    expect(onClick).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
