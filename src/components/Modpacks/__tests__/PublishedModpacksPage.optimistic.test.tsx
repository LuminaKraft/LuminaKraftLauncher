import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import toast from 'react-hot-toast';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts?.error ? `${key}:${opts.error}` : key),
    i18n: { language: 'en' },
  }),
}));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));

const service = {
  canManageModpacks: vi.fn(),
  getUserModpacks: vi.fn(),
  updateModpack: vi.fn(),
  deleteModpack: vi.fn(),
  clearCache: vi.fn(),
};
const auth = {
  getDiscordAccount: vi.fn(),
  ensureRolesFresh: vi.fn(),
  clearPermissionCache: vi.fn(),
  syncDiscordRoles: vi.fn(),
};

vi.mock('../../../services/modpackManagementService', () => ({
  default: { getInstance: () => service },
}));
vi.mock('../../../services/authService', () => ({
  default: { getInstance: () => auth },
}));
vi.mock('../../../services/supabaseClient', () => {
  const single = vi.fn(async () => ({ data: { partner_id: null } }));
  const chain: Record<string, unknown> = {};
  chain.select = () => chain;
  chain.eq = () => chain;
  chain.single = single;
  return {
    supabase: {
      auth: {
        onAuthStateChange: vi.fn(() => ({ data: { subscription: { unsubscribe: vi.fn() } } })),
        getUser: vi.fn(async () => ({ data: { user: { id: 'u1' } } })),
      },
      from: vi.fn(() => chain),
    },
  };
});

import { PublishedModpacksPage } from '../PublishedModpacksPage';

const pack = (id: string, active: boolean) => ({
  id,
  slug: id,
  category: 'community',
  name_i18n: { en: `Pack ${id}` },
  version: '1.0.0',
  minecraft_version: '1.20.1',
  modloader: 'forge',
  upload_status: 'completed',
  is_active: active,
  logo_url: null,
  created_at: '',
  updated_at: '',
  author_id: 'u1',
});

/** A server answer the test resolves by hand, to look at the page while it is "in flight" */
function deferred<T>() {
  let resolve!: (_v: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

const card = (name: string) => screen.getByText(name).closest('.group') as HTMLElement;
const hideBtn = (name: string) => card(name).querySelector('button.flex-1:nth-of-type(2)') as HTMLElement;
const isShownAsActive = (name: string) => card(name).textContent!.includes('publishedModpacks.status.active');

async function renderPage(packs = [pack('a', true), pack('b', true)]) {
  service.getUserModpacks.mockResolvedValue(packs);
  render(<PublishedModpacksPage />);
  await screen.findByText('Pack a');
}

describe('PublishedModpacksPage: optimistic hide, show and delete', () => {
  beforeEach(() => {
    vi.mocked(toast.error).mockReset();
    service.canManageModpacks.mockResolvedValue({ canManage: true, role: 'user', partnerName: null });
    service.updateModpack.mockReset();
    service.deleteModpack.mockReset();
    auth.getDiscordAccount.mockResolvedValue(null);
    auth.ensureRolesFresh.mockResolvedValue(undefined);
  });

  it('hides a modpack at once and keeps it hidden when the server accepts', async () => {
    const server = deferred<{ success: boolean }>();
    service.updateModpack.mockReturnValue(server.promise);
    await renderPage();

    fireEvent.click(hideBtn('Pack a'));
    // The card flipped before the server answered
    await waitFor(() => expect(isShownAsActive('Pack a')).toBe(false));

    await act(async () => server.resolve({ success: true }));
    expect(service.updateModpack).toHaveBeenCalledWith('a', { isActive: false });
    expect(isShownAsActive('Pack a')).toBe(false);
    expect(isShownAsActive('Pack b')).toBe(true);
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('shows a hidden modpack at once and keeps it shown when the server accepts', async () => {
    service.updateModpack.mockResolvedValue({ success: true });
    await renderPage([pack('a', false), pack('b', true)]);
    expect(isShownAsActive('Pack a')).toBe(false);

    fireEvent.click(hideBtn('Pack a'));
    await waitFor(() => expect(isShownAsActive('Pack a')).toBe(true));
    await waitFor(() => expect(service.updateModpack).toHaveBeenCalledWith('a', { isActive: true }));
    expect(isShownAsActive('Pack a')).toBe(true);
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('puts the card back and shows the error when the server refuses', async () => {
    service.updateModpack.mockResolvedValue({ success: false, error: 'RLS denied' });
    await renderPage();

    fireEvent.click(hideBtn('Pack a'));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('publishedModpacks.toast.updateError:RLS denied'));
    expect(isShownAsActive('Pack a')).toBe(true);
    expect(isShownAsActive('Pack b')).toBe(true); // other cards untouched
  });

  it('puts the card back and shows a generic error when the call throws', async () => {
    service.updateModpack.mockRejectedValue(new Error('network'));
    await renderPage();

    fireEvent.click(hideBtn('Pack a'));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('publishedModpacks.toast.updateFailed'));
    expect(isShownAsActive('Pack a')).toBe(true);
  });

  async function confirmDelete(name: string) {
    fireEvent.click(card(name).querySelector('button.bg-red-600') as HTMLElement);
    fireEvent.click(await screen.findByText('publishedModpacks.deleteDialog.confirm'));
  }

  it('removes the card at once on delete and keeps it removed when the server accepts', async () => {
    const server = deferred<{ success: boolean }>();
    service.deleteModpack.mockReturnValue(server.promise);
    await renderPage();

    await confirmDelete('Pack a');
    await waitFor(() => expect(screen.queryByText('Pack a')).not.toBeInTheDocument());
    expect(screen.getByText('Pack b')).toBeInTheDocument();

    await act(async () => server.resolve({ success: true }));
    expect(service.deleteModpack).toHaveBeenCalledWith('a');
    expect(screen.queryByText('Pack a')).not.toBeInTheDocument();
    expect(toast.error).not.toHaveBeenCalled();
  });

  it('brings the card back and shows the error when the delete is refused', async () => {
    service.deleteModpack.mockResolvedValue({ success: false, error: 'Insufficient permissions' });
    await renderPage();

    await confirmDelete('Pack a');
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('publishedModpacks.toast.deleteError:Insufficient permissions'));
    expect(screen.getByText('Pack a')).toBeInTheDocument();
    expect(screen.getByText('Pack b')).toBeInTheDocument();
  });

  it('tells the administrator when a failed delete left the modpack hidden', async () => {
    service.deleteModpack.mockResolvedValue({ success: false, error: 'x', hidden: true });
    await renderPage();

    await confirmDelete('Pack a');
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('errors.deleteLeftHidden', { duration: 15000 }));
    expect(screen.getByText('Pack a')).toBeInTheDocument();
  });

  it('brings the card back when the delete throws', async () => {
    service.deleteModpack.mockRejectedValue(new Error('boom'));
    await renderPage();

    await confirmDelete('Pack a');
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('publishedModpacks.toast.deleteFailed'));
    expect(screen.getByText('Pack a')).toBeInTheDocument();
  });
  describe('two operations in a row on the same modpack', () => {
    it('ends where the server is when the first fails and the second succeeds', async () => {
      service.updateModpack
        .mockResolvedValueOnce({ success: false, error: 'first refused' })
        .mockResolvedValueOnce({ success: true });
      await renderPage();

      fireEvent.click(hideBtn('Pack a')); // hide
      fireEvent.click(hideBtn('Pack a')); // change of mind: show again
      await waitFor(() => expect(service.updateModpack).toHaveBeenCalledTimes(2));
      await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));

      // The server never hid it (the first was refused, the second only re-showed it)
      expect(isShownAsActive('Pack a')).toBe(true);
    });

    it('ends where the server is when both are refused', async () => {
      service.updateModpack.mockResolvedValue({ success: false, error: 'refused' });
      await renderPage();

      fireEvent.click(hideBtn('Pack a'));
      fireEvent.click(hideBtn('Pack a'));
      await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(2));

      // Nothing ever changed on the server: the card must read "active", as it did
      expect(isShownAsActive('Pack a')).toBe(true);
    });

    it('does not delete a modpack whose hide is still pending behind a failure', async () => {
      service.updateModpack.mockResolvedValue({ success: false, error: 'refused' });
      service.deleteModpack.mockResolvedValue({ success: true });
      await renderPage();

      fireEvent.click(hideBtn('Pack a'));
      await confirmDelete('Pack a');
      await waitFor(() => expect(service.deleteModpack).toHaveBeenCalledWith('a'));
      expect(screen.queryByText('Pack a')).not.toBeInTheDocument();
    });
  });
});
