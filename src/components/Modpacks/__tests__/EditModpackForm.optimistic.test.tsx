import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));
vi.mock('react-hot-toast', () => ({
  default: Object.assign(vi.fn(), {
    success: vi.fn(), error: vi.fn(), loading: vi.fn(() => 'toast-id'), dismiss: vi.fn(),
  }),
}));

const service = {
  updateModpack: vi.fn(),
  deleteModpack: vi.fn(),
  getModpackFeatures: vi.fn(),
  getModpackImages: vi.fn(),
  getModpackVersions: vi.fn(),
};
vi.mock('../../../services/modpackManagementService', () => ({
  default: { getInstance: () => service },
}));
vi.mock('../../../services/authService', () => ({
  default: { getInstance: () => ({ ensureRolesFresh: vi.fn() }) },
}));
const { uploadToR2 } = vi.hoisted(() => ({ uploadToR2: vi.fn() }));
vi.mock('../../../services/r2UploadService', async importOriginal => {
  const actual = await importOriginal<typeof import('../../../services/r2UploadService')>();
  return { ...actual, default: { uploadToR2 } };
});
vi.mock('../../../hooks/useModpackValidation', () => ({
  useModpackValidation: () => ({
    manifestParsed: true, validationStatus: 'valid', validateAndParseManifest: vi.fn().mockResolvedValue(true),
    resetValidation: vi.fn(), setShowValidationDialog: vi.fn(), showValidationDialog: false,
  }),
}));

const modpackRow = { name_i18n: { en: 'Pack', es: 'Pack' }, is_active: true, is_coming_soon: false, category: 'community', version: '1.2.0' };
vi.mock('../../../services/supabaseClient', () => {
  const chain: Record<string, unknown> = {};
  chain.select = () => chain;
  chain.eq = () => chain;
  chain.single = async () => ({ data: modpackRow, error: null });
  return { supabase: { from: () => chain } };
});

import { EditModpackForm } from '../EditModpackForm';
import { OfficialPublicationUnconfirmed } from '../../../services/r2UploadService';

function deferred<T>() {
  let resolve!: (_v: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

const visibilityBtn = () =>
  screen.getByText(/editModpack\.settings\.(hideModpack|publishModpack)/);
const comingSoonBtn = () =>
  screen.getByText(/editModpack\.settings\.(removeComingSoon|markAsComingSoon)/);

async function renderSettingsTab(onNavigate = vi.fn()) {
  // The form reopens on the tab it was last on, so land straight on Settings
  localStorage.setItem('editModpackFormModpackId', 'pack-1');
  localStorage.setItem('editModpackFormTab', 'settings');
  render(<EditModpackForm modpackId="pack-1" onNavigate={onNavigate} />);
  await screen.findByText('editModpack.settings.visibility');
  return onNavigate;
}

async function confirmDelete() {
  fireEvent.click(screen.getByText('editModpack.settings.deleteModpack'));
  fireEvent.click(await screen.findByText('editModpack.settings.deleteForever'));
}

describe('EditModpackForm: optimistic switches and delete', () => {
  beforeEach(() => {
    vi.mocked(toast.error).mockReset();
    vi.mocked(invoke).mockResolvedValue([]);
    service.updateModpack.mockReset();
    service.deleteModpack.mockReset();
    service.getModpackFeatures.mockResolvedValue({ success: true, data: [] });
    service.getModpackImages.mockResolvedValue({ success: true, data: [] });
    service.getModpackVersions.mockResolvedValue({ success: true, data: [] });
  });

  it('flips visibility at once and keeps it when the server accepts', async () => {
    const server = deferred<{ success: boolean }>();
    service.updateModpack.mockReturnValue(server.promise);
    await renderSettingsTab();
    expect(visibilityBtn().textContent).toBe('editModpack.settings.hideModpack');

    fireEvent.click(visibilityBtn());
    expect(visibilityBtn().textContent).toBe('editModpack.settings.publishModpack'); // before the answer
    await waitFor(() => expect(service.updateModpack).toHaveBeenCalledWith('pack-1', { isActive: false }));

    await act(async () => server.resolve({ success: true }));
    expect(visibilityBtn().textContent).toBe('editModpack.settings.publishModpack');
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('marks the switch as saving until the server answers, then clears it', async () => {
    const server = deferred<{ success: boolean }>();
    service.updateModpack.mockReturnValue(server.promise);
    await renderSettingsTab();
    expect(visibilityBtn()).toHaveAttribute('aria-busy', 'false');

    fireEvent.click(visibilityBtn());
    expect(visibilityBtn()).toHaveAttribute('aria-busy', 'true');
    expect(comingSoonBtn()).toHaveAttribute('aria-busy', 'false'); // the other switch is not affected

    await act(async () => server.resolve({ success: true }));
    expect(visibilityBtn()).toHaveAttribute('aria-busy', 'false');
  });

  it('clears the saving mark when the server refuses too', async () => {
    service.updateModpack.mockResolvedValue({ success: false, error: 'no' });
    await renderSettingsTab();

    fireEvent.click(visibilityBtn());
    await waitFor(() => expect(toast.error).toHaveBeenCalled());
    await waitFor(() => expect(visibilityBtn()).toHaveAttribute('aria-busy', 'false'));
  });

  it('puts visibility back and shows the error when the server refuses', async () => {
    service.updateModpack.mockResolvedValue({ success: false, error: 'RLS denied' });
    await renderSettingsTab();

    fireEvent.click(visibilityBtn());
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('toast.visibilityFailed'));
    expect(visibilityBtn().textContent).toBe('editModpack.settings.hideModpack');
  });

  it('puts visibility back when the call throws', async () => {
    service.updateModpack.mockRejectedValue(new Error('network'));
    await renderSettingsTab();

    fireEvent.click(visibilityBtn());
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('toast.visibilityFailed'));
    expect(visibilityBtn().textContent).toBe('editModpack.settings.hideModpack');
  });

  it('flips coming-soon at once, and puts it back with its own error when refused', async () => {
    service.updateModpack.mockResolvedValue({ success: false, error: 'nope' });
    await renderSettingsTab();
    expect(comingSoonBtn().textContent).toBe('editModpack.settings.markAsComingSoon');

    fireEvent.click(comingSoonBtn());
    expect(comingSoonBtn().textContent).toBe('editModpack.settings.removeComingSoon');
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('toast.comingSoonFailed'));
    expect(comingSoonBtn().textContent).toBe('editModpack.settings.markAsComingSoon');
    // The other switch was never touched
    expect(visibilityBtn().textContent).toBe('editModpack.settings.hideModpack');
  });

  it('leaves the editor only after the delete is accepted', async () => {
    const server = deferred<{ success: boolean }>();
    service.deleteModpack.mockReturnValue(server.promise);
    const onNavigate = await renderSettingsTab();

    await confirmDelete();
    expect(onNavigate).not.toHaveBeenCalled();

    await act(async () => server.resolve({ success: true }));
    expect(onNavigate).toHaveBeenCalledWith('my-modpacks');
  });

  it('stays in the editor and shows the error when the delete is refused', async () => {
    service.deleteModpack.mockResolvedValue({ success: false, error: 'Insufficient permissions' });
    const onNavigate = await renderSettingsTab();

    await confirmDelete();
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('toast.deleteModpackFailed', { id: 'toast-id' }));
    expect(onNavigate).not.toHaveBeenCalled();
  });
  describe('two switches in a row', () => {
    it('ends where the server is when the first is refused and the second accepted', async () => {
      service.updateModpack
        .mockResolvedValueOnce({ success: false, error: 'first refused' })
        .mockResolvedValueOnce({ success: true });
      await renderSettingsTab();

      fireEvent.click(visibilityBtn()); // hide
      fireEvent.click(visibilityBtn()); // show again
      await waitFor(() => expect(service.updateModpack).toHaveBeenCalledTimes(2));
      await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));

      expect(visibilityBtn().textContent).toBe('editModpack.settings.hideModpack'); // still visible, as on the server
    });

    it('ends where the server is when both are refused', async () => {
      service.updateModpack.mockResolvedValue({ success: false, error: 'refused' });
      await renderSettingsTab();

      fireEvent.click(visibilityBtn());
      fireEvent.click(visibilityBtn());
      await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(2));

      expect(visibilityBtn().textContent).toBe('editModpack.settings.hideModpack');
    });
  });
});

describe('EditModpackForm: official release confirmation', () => {
  beforeEach(() => {
    modpackRow.category = 'official';
    uploadToR2.mockReset();
    service.updateModpack.mockReset();
    service.getModpackVersions.mockReset().mockResolvedValue({ success: true, data: [] });
    vi.mocked(toast.error).mockClear();
    vi.mocked(toast.success).mockClear();
  });

  async function submitVersion() {
    localStorage.setItem('editModpackFormModpackId', 'pack-1');
    localStorage.setItem('editModpackFormTab', 'versions');
    const { container } = render(<EditModpackForm modpackId="pack-1" />);
    const button = await screen.findByRole('button', { name: 'editModpack.versions.publishVersion' });
    const archive = new File(['synthetic archive'], 'fixture.zip');
    fireEvent.change(container.querySelector('#zip-upload')!, { target: { files: [archive] } });
    fireEvent.change(screen.getByPlaceholderText('editModpack.versions.versionPlaceholder'), { target: { value: '1.3.0' } });
    fireEvent.change(screen.getByPlaceholderText('- Added new items...'), { target: { value: 'New' } });
    fireEvent.change(screen.getByPlaceholderText('- Nuevos items...'), { target: { value: 'Nuevo' } });
    fireEvent.click(button);
    await waitFor(() => expect(uploadToR2).toHaveBeenCalledWith(
      archive, 'pack-1', 'modpack', expect.any(Function), undefined,
      expect.objectContaining({ expectedVersion: '1.2.0', version: '1.3.0', changelog: { en: 'New', es: 'Nuevo' } }),
    ));
    expect(service.updateModpack).not.toHaveBeenCalled();
  }

  it('shows success only after confirmation and preserves it if the list refresh fails', async () => {
    const server = deferred<{ fileUrl: string; fileSize: number }>();
    uploadToR2.mockReturnValue(server.promise);
    service.getModpackVersions.mockResolvedValueOnce({ success: true, data: [] })
      .mockRejectedValueOnce(new Error('Fixture refresh failed'));
    await submitVersion();
    expect(toast.success).not.toHaveBeenCalled();

    await act(async () => server.resolve({ fileUrl: 'https://fixture.invalid/release.zip', fileSize: 1 }));
    expect(toast.success).toHaveBeenCalledWith('toast.versionPublished', { id: 'toast-id' });
    expect(toast.error).not.toHaveBeenCalled();
    expect(screen.getByText(/^v1.3.0/)).toBeInTheDocument();
  });

  it('keeps the previous version and entered changelog when the server does not confirm', async () => {
    uploadToR2.mockRejectedValue(new OfficialPublicationUnconfirmed());
    await submitVersion();
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('errors.versionConfirmationPending', { id: 'toast-id' }));
    expect(toast.success).not.toHaveBeenCalled();
    expect(screen.getByText(/^v1.2.0/)).toBeInTheDocument();
    expect(screen.getByPlaceholderText('- Nuevos items...')).toHaveValue('Nuevo');
  });
});
