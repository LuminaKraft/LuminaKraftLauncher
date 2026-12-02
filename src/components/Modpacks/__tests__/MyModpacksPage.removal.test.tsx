import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, act } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import type { ModpackState, ModpackStatus } from '../../../types/launcher';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));

const launcher = {
  installModpackFromZip: vi.fn(),
  refreshData: vi.fn(),
  modpackStates: {} as Record<string, ModpackState>,
};
vi.mock('../../../contexts/LauncherContext', () => ({ useLauncher: () => launcher }));
vi.mock('../../../services/launcherService', () => ({
  default: { getInstance: () => ({ fetchModpackDetails: vi.fn(async () => null) }) },
}));
vi.mock('../../../services/modpackValidationService', () => ({
  default: { getInstance: () => ({}) },
}));
vi.mock('../../../hooks/useMediaQuery', () => ({ useMediaQuery: () => false }));
vi.mock('../ModpackCard', () => ({
  default: ({ modpack, state }: { modpack: { id: string }; state: ModpackState }) => (
    <div data-testid={`card-${modpack.id}`}>{state.status}</div>
  ),
}));
vi.mock('../ModpackDetailsRefactored', () => ({ default: () => null }));
vi.mock('../ModpackValidationDialog', () => ({ default: () => null }));

import { MyModpacksPage } from '../MyModpacksPage';

/** What get_local_modpacks finds on disk */
let disk: string[] = [];

const instance = (id: string) => ({
  id,
  name: `Pack ${id}`,
  version: '1.0.0',
  minecraftVersion: '1.20.1',
  modloader: 'fabric',
  modloaderVersion: '0.16.10',
  installedAt: '2026-01-01T00:00:00Z',
});

const state = (status: ModpackStatus, percentage = 0) =>
  ({ status, installed: status === 'installed', downloading: false, progress: { percentage } }) as ModpackState;

const diskReads = () => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'get_local_modpacks').length;

async function renderPage(ids: string[], states: Record<string, ModpackState>) {
  disk = ids;
  launcher.modpackStates = states;
  const view = render(<MyModpacksPage />);
  for (const id of ids) await screen.findByTestId(`card-${id}`);
  // With nothing installing, mounting schedules a second read 100 ms later: let it pass,
  // or it hides whether a later change reads the disk
  await act(() => new Promise<void>((resolve) => setTimeout(resolve, 150)));
  return async (next: Record<string, ModpackState>) => {
    launcher.modpackStates = next;
    await act(async () => { view.rerender(<MyModpacksPage />); });
  };
}

describe('MyModpacksPage: reading the instances again', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockImplementation(async (cmd: string) => {
      if (cmd === 'get_local_modpacks') return JSON.stringify(disk.map(instance));
      return null;
    });
  });

  it('drops the card of a deleted modpack', async () => {
    const change = await renderPage(['a', 'b'], { a: state('installed'), b: state('installed') });

    await change({ a: state('removing'), b: state('installed') });
    disk = ['b'];
    await change({ a: state('not_installed'), b: state('installed') });

    await waitFor(() => expect(screen.queryByTestId('card-a')).not.toBeInTheDocument());
    expect(screen.getByTestId('card-b')).toBeInTheDocument();
  });

  it('drops it while another modpack is still installing', async () => {
    const change = await renderPage(['a'], { a: state('installed'), c: state('installing', 10) });

    await change({ a: state('removing'), c: state('installing', 20) });
    disk = [];
    await change({ a: state('not_installed'), c: state('installing', 30) });

    await waitFor(() => expect(screen.queryByTestId('card-a')).not.toBeInTheDocument());
    expect(screen.getByTestId('card-c')).toHaveTextContent('installing');
  });

  it('does not read the disk again for a refused delete', async () => {
    const change = await renderPage(['a'], { a: state('installed') });
    const before = diskReads();

    await change({ a: state('removing') });
    await change({ a: state('installed') });

    expect(diskReads()).toBe(before);
  });

  it.each<ModpackStatus>(['updating', 'repairing', 'reinstalling', 'running'])(
    'does not read the disk again on every change of a modpack %s',
    async (status) => {
      const change = await renderPage(['a'], { a: state(status, 10) });
      const before = diskReads();

      await change({ a: state(status, 50) });
      await change({ a: state(status, 90) });

      expect(diskReads()).toBe(before);
      expect(screen.getByTestId('card-a')).toHaveTextContent(status);
    },
  );

  it('shows a modpack once its install finishes', async () => {
    const change = await renderPage(['a'], { a: state('installed'), c: state('installing', 10) });

    disk = ['a', 'c'];
    await change({ a: state('installed'), c: state('installed') });

    await waitFor(() => expect(screen.getByTestId('card-c')).toHaveTextContent('installed'));
  });
});
