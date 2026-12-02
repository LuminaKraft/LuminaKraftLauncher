import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import ProfileOptionsModal from '../ProfileOptionsModal';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));
vi.mock('../../../contexts/LauncherContext', () => ({
  useLauncher: () => ({
    userSettings: { allocatedRam: 4096 },
    repairModpack: vi.fn(),
    reinstallModpack: vi.fn(),
  }),
}));
vi.mock('../WorldBackups', () => ({ default: () => <div>world-backups</div> }));

const invokeMock = vi.mocked(invoke);

function setup(extra: { onClose?: () => void } = {}) {
  const onClose = extra.onClose ?? vi.fn();
  const onCardClick = vi.fn();
  render(
    <div onClick={onCardClick}>
      <ProfileOptionsModal modpackId="pack" modpackName="Pack" isOpen onClose={onClose} />
    </div>,
  );
  return { onClose, onCardClick };
}

describe('ProfileOptionsModal', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === 'get_system_memory') return 16 * 1024 ** 3;
      if (cmd === 'get_launcher_data_dir_path') return '/data';
      return null;
    });
  });

  it('is a dialog named by its title, with cancel and done in the footer', () => {
    setup();
    expect(screen.getByRole('dialog', { name: 'profileOptions.title' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'profileOptions.cancel' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'profileOptions.done' })).toBeInTheDocument();
  });

  it('closes with Esc, with the X and with cancel, but not by clicking outside', async () => {
    const { onClose } = setup();
    fireEvent.keyDown(screen.getByRole('button', { name: 'profileOptions.done' }), { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'common.close' }));
    expect(onClose).toHaveBeenCalledTimes(2);

    fireEvent.click(screen.getByRole('button', { name: 'profileOptions.cancel' }));
    expect(onClose).toHaveBeenCalledTimes(3);

    fireEvent.pointerDown(document.body);
    fireEvent.mouseDown(document.body);
    fireEvent.click(document.body);
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it('cannot be closed while it is saving', async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === 'update_instance_ram_settings') return new Promise(() => {}); // never answers
      if (cmd === 'get_system_memory') return Promise.resolve(16 * 1024 ** 3);
      return Promise.resolve(null);
    });
    const { onClose } = setup();

    fireEvent.click(screen.getByRole('button', { name: 'profileOptions.done' }));
    await waitFor(() => expect(screen.getByText('profileOptions.saving')).toBeInTheDocument());

    fireEvent.keyDown(screen.getByText('profileOptions.title'), { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: 'common.close' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'profileOptions.cancel' })).toBeDisabled();
  });

  it('does not let a click inside reach the card that opened it', () => {
    const { onCardClick } = setup();
    fireEvent.click(screen.getByText('world-backups'));
    expect(onCardClick).not.toHaveBeenCalled();
  });
});
