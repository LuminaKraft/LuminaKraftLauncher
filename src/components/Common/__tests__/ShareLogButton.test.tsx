import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import { ShareLogButton } from '../ShareLogButton';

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

describe('ShareLogButton', () => {
  beforeEach(() => {
    Object.assign(navigator, { clipboard: { writeText: vi.fn().mockResolvedValue(undefined) } });
  });

  it('shows what will be hidden before uploading, and the censored preview', async () => {
    invokeMock.mockResolvedValueOnce({
      counts: { tokens: 2, ips: 1, emails: 0, paths: 0 },
      previewLines: ['line with [REDACTED_TOKEN]'],
      truncated: false,
    });
    render(<ShareLogButton modpackId="demo" />);

    fireEvent.click(screen.getByRole('button', { name: /shareLog.button/ }));

    await waitFor(() => expect(screen.getByTestId('share-log-summary')).toBeInTheDocument());
    expect(invokeMock).toHaveBeenCalledWith('preview_shared_log', { modpackId: 'demo' });
    expect(screen.getByTestId('share-log-summary').textContent).toBe('shareLog.hiddenSummary: 2 tokens and 1 ips');

    fireEvent.click(screen.getByText('shareLog.preview'));
    expect(screen.getByText('line with [REDACTED_TOKEN]')).toBeInTheDocument();

    invokeMock.mockResolvedValueOnce('https://mclo.gs/abc');
    fireEvent.click(screen.getByText('shareLog.confirmButton'));
    await waitFor(() => expect(screen.getByText('mclo.gs/abc')).toBeInTheDocument());
    expect(invokeMock).toHaveBeenLastCalledWith('share_instance_log', { modpackId: 'demo' });
  });

  it('says so when nothing had to be hidden', async () => {
    invokeMock.mockResolvedValueOnce({
      counts: { tokens: 0, ips: 0, emails: 0, paths: 0 },
      previewLines: [],
      truncated: true,
    });
    render(<ShareLogButton modpackId="demo" />);
    fireEvent.click(screen.getByRole('button', { name: /shareLog.button/ }));

    await waitFor(() => expect(screen.getByTestId('share-log-summary').textContent).toBe('shareLog.nothingHidden'));
    expect(screen.getByText('shareLog.truncated')).toBeInTheDocument();
  });

  it('does not open the confirmation when there is no log', async () => {
    invokeMock.mockRejectedValueOnce('LOG_NOT_FOUND');
    render(<ShareLogButton modpackId="demo" />);
    fireEvent.click(screen.getByRole('button', { name: /shareLog.button/ }));

    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('shareLog.noLog'));
    expect(screen.queryByText('shareLog.confirmButton')).not.toBeInTheDocument();
  });
});
