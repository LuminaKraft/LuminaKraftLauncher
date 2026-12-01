import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import { SupportLogs } from '../SupportLogs';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options && 'count' in options ? `${options.count} ${key.split('.').pop()}` : options && 'list' in options ? `${key}: ${options.list}` : key,
    i18n: { language: 'en' },
  }),
}));

vi.mock('react-hot-toast', () => ({
  default: { success: vi.fn(), error: vi.fn() },
}));

const invokeMock = vi.mocked(invoke);

describe('SupportLogs', () => {
  let writeText: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    invokeMock.mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
    writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
  });

  it('copies the censored launcher log of the chosen session', async () => {
    invokeMock.mockResolvedValueOnce({ text: 'censored [REDACTED_IP]', counts: { tokens: 0, ips: 1, emails: 0, paths: 0 } });
    render(<SupportLogs />);

    fireEvent.change(screen.getByLabelText('settings.supportLogs.whichLog'), { target: { value: 'previous' } });
    fireEvent.click(screen.getByRole('button', { name: /settings.supportLogs.copyRedacted/ }));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith('censored [REDACTED_IP]'));
    expect(invokeMock).toHaveBeenCalledWith('copy_launcher_log', { previous: true });
    expect(toast.success).toHaveBeenCalledWith('settings.supportLogs.copiedHidden: 1 ips');
  });

  it('never copies anything when redaction fails', async () => {
    invokeMock.mockRejectedValueOnce('boom');
    render(<SupportLogs />);
    fireEvent.click(screen.getByRole('button', { name: /settings.supportLogs.copyRedacted/ }));

    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('settings.supportLogs.copyFailed'));
    expect(writeText).not.toHaveBeenCalled();
    expect(invokeMock).toHaveBeenCalledWith('copy_launcher_log', { previous: false });
  });

  it('says when the launcher log does not exist', async () => {
    invokeMock.mockRejectedValueOnce('LOG_NOT_FOUND');
    render(<SupportLogs />);
    fireEvent.click(screen.getByRole('button', { name: /settings.supportLogs.copyRedacted/ }));

    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('settings.supportLogs.noLog'));
  });
});
