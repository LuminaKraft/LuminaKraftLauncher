import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import LogsSection from '../LogsSection';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => (options && 'list' in options ? `${key}: ${options.list}` : key),
    i18n: { language: 'en' },
  }),
}));

vi.mock('react-hot-toast', () => ({
  default: { success: vi.fn(), error: vi.fn() },
}));

vi.mock('../../../../../contexts/AnimationContext', () => ({
  useAnimation: () => ({
    getAnimationClass: (base: string) => base,
    getAnimationStyle: (style: object) => style,
  }),
}));

vi.mock('@tauri-apps/plugin-dialog', () => ({ save: vi.fn() }));
vi.mock('@tauri-apps/plugin-fs', () => ({ writeTextFile: vi.fn() }));

const invokeMock = vi.mocked(invoke);
const writeText = vi.fn();

describe('LogsSection "Copy"', () => {
  beforeEach(() => {
    writeText.mockReset().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
  });

  it('copies the text redacted by Rust, not the raw lines', async () => {
    invokeMock.mockResolvedValueOnce({ text: 'redacted text', counts: { tokens: 1, ips: 0, emails: 0, paths: 0 } });
    render(<LogsSection logs={['--accessToken secret', 'second line']} modpackId="demo" />);

    fireEvent.click(screen.getByText('modpacks.copy'));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith('redacted text'));
    expect(invokeMock).toHaveBeenCalledWith('redact_log_text', { text: '--accessToken secret\nsecond line' });
    expect(toast.success).toHaveBeenCalledWith(expect.stringContaining('modpacks.logsCopiedHidden'));
  });

  it('copies nothing if redaction fails', async () => {
    invokeMock.mockRejectedValueOnce('boom');
    render(<LogsSection logs={['--accessToken secret']} modpackId="demo" />);

    fireEvent.click(screen.getByText('modpacks.copy'));

    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('modpacks.logsCopyFailed'));
    expect(writeText).not.toHaveBeenCalled();
  });
});
