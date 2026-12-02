import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import { TierSelector } from '../TierSelector';
import en from '../../../locales/en/common.json';
import es from '../../../locales/es/common.json';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));

const invokeMock = vi.mocked(invoke);
const TIERS = {
  tiers: [
    { id: 'low', disabledCount: 3 },
    { id: 'medium', disabledCount: 1 },
    { id: 'high', disabledCount: 0 },
  ],
  current: 'medium',
  default: 'medium',
};

function backend(setResult: () => Promise<unknown>) {
  invokeMock.mockImplementation(async (cmd: string) => {
    if (cmd === 'get_instance_tiers') return TIERS;
    if (cmd === 'get_system_memory') return 16 * 1024 * 1024 * 1024;
    if (cmd === 'set_instance_tier') return setResult();
    return undefined;
  });
}

describe('TierSelector', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it('renders nothing for a modpack without tiers', async () => {
    invokeMock.mockResolvedValue(null);
    const { container } = render(<TierSelector modpackId="pack" installed />);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith('get_instance_tiers', { modpackId: 'pack' }));
    expect(container).toBeEmptyDOMElement();
  });

  it('does not ask the backend when the modpack is not installed', () => {
    render(<TierSelector modpackId="pack" installed={false} />);
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('switches tier and marks the suggested one for this PC', async () => {
    backend(async () => undefined);
    render(<TierSelector modpackId="pack" installed />);
    await waitFor(() => expect(screen.getByText('tiers.low')).toBeInTheDocument());
    await waitFor(() => expect(screen.getByText('tiers.suggested')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: /tiers\.high/ }));
    await waitFor(() => expect(toast.success).toHaveBeenCalled());
    expect(invokeMock).toHaveBeenCalledWith('set_instance_tier', { modpackId: 'pack', tier: 'high' });
    expect(screen.getByRole('button', { name: /tiers\.high/ })).toHaveAttribute('aria-pressed', 'true');
  });

  it('rolls back and explains when the switch is refused', async () => {
    backend(async () => {
      throw 'TIER_BUSY';
    });
    render(<TierSelector modpackId="pack" installed />);
    await waitFor(() => expect(screen.getByText('tiers.low')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: /tiers\.low/ }));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('tiers.errors.busy'));
    expect(screen.getByRole('button', { name: /tiers\.medium/ })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: /tiers\.low/ })).toHaveAttribute('aria-pressed', 'false');
  });
});

describe('tiers translations', () => {
  it('exist in es and en with the same keys', () => {
    const keys = (o: Record<string, unknown>): string[] => Object.keys(o).sort();
    expect(keys((en as any).tiers)).toEqual(keys((es as any).tiers));
    expect(keys((en as any).tiers.errors)).toEqual(keys((es as any).tiers.errors));
  });
});
