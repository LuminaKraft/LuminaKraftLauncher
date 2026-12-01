import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import toast from 'react-hot-toast';
import JavaRuntimeSettings from '../JavaRuntimeSettings';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key} ${JSON.stringify(options)}` : key,
    i18n: { language: 'en' },
  }),
}));

vi.mock('react-hot-toast', () => ({
  default: { success: vi.fn(), error: vi.fn() },
}));

const invokeMock = vi.mocked(invoke);
type Handler = (_event: { payload: unknown }) => void;
const handlers: Record<string, Handler> = {};

const INSTALLED = {
  installed: [{ component: 'java-runtime-delta', major: 21, release: 'jdk-21.0.13.1+2', bytes: 150 * 1024 * 1024 }],
  downloading: [],
};

beforeEach(() => {
  for (const key of Object.keys(handlers)) delete handlers[key];
  vi.mocked(listen).mockImplementation(((event: string, handler: Handler) => {
    handlers[event] = handler;
    return Promise.resolve(() => { delete handlers[event]; });
  }) as unknown as typeof listen);
});

describe('JavaRuntimeSettings', () => {
  it('toggles the option through the settings form', async () => {
    invokeMock.mockResolvedValue({ installed: [], downloading: [] });
    const onChange = vi.fn();
    render(<JavaRuntimeSettings enabled={false} onEnabledChange={onChange} />);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith('get_java_runtime_info'));

    fireEvent.click(screen.getByLabelText('settings.javaRuntime.temurin'));
    expect(onChange).toHaveBeenCalledWith(true);
    // Nothing installed: no delete button
    expect(screen.queryByText(/settings.javaRuntime.remove/)).toBeNull();
  });

  it('shows download progress from events', async () => {
    invokeMock.mockResolvedValue({ installed: [], downloading: ['java-runtime-delta'] });
    render(<JavaRuntimeSettings enabled onEnabledChange={vi.fn()} />);
    await waitFor(() => expect(handlers['java-runtime-progress']).toBeDefined());

    act(() => {
      handlers['java-runtime-progress']({ payload: { component: 'java-runtime-delta', major: 21, downloaded: 25, total: 100 } });
    });
    expect(screen.getByRole('status').textContent).toBe('settings.javaRuntime.downloading {"major":21,"percent":25}');

    act(() => {
      handlers['java-runtime-ready']({ payload: { component: 'java-runtime-delta' } });
    });
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('asks before deleting and then deletes', async () => {
    invokeMock.mockResolvedValueOnce(INSTALLED);
    render(<JavaRuntimeSettings enabled={false} onEnabledChange={vi.fn()} />);

    const removeButton = await screen.findByText('settings.javaRuntime.remove {"size":150}');
    expect(screen.getByText(/Java 21 \(jdk-21.0.13.1\+2\)/)).toBeInTheDocument();

    fireEvent.click(removeButton);
    expect(screen.getByText('settings.javaRuntime.removeConfirm')).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith('remove_java_runtimes');

    invokeMock.mockResolvedValueOnce(157286400); // remove_java_runtimes
    invokeMock.mockResolvedValueOnce({ installed: [], downloading: [] }); // refresh
    fireEvent.click(screen.getByText('common.confirm'));

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith('remove_java_runtimes'));
    await waitFor(() => expect(screen.queryByText(/settings.javaRuntime.remove/)).toBeNull());
  });

  it('explains BUSY instead of deleting while a game or download runs', async () => {
    invokeMock.mockResolvedValueOnce(INSTALLED);
    render(<JavaRuntimeSettings enabled onEnabledChange={vi.fn()} />);
    fireEvent.click(await screen.findByText('settings.javaRuntime.remove {"size":150}'));

    invokeMock.mockRejectedValueOnce('BUSY');
    fireEvent.click(screen.getByText('common.confirm'));

    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('settings.javaRuntime.busy'));
    // Still offered: nothing was deleted
    expect(screen.getByText('settings.javaRuntime.removeConfirm')).toBeInTheDocument();
  });

  it('cancel keeps everything', async () => {
    invokeMock.mockResolvedValueOnce(INSTALLED);
    render(<JavaRuntimeSettings enabled onEnabledChange={vi.fn()} />);
    fireEvent.click(await screen.findByText('settings.javaRuntime.remove {"size":150}'));
    fireEvent.click(screen.getByText('common.cancel'));
    expect(screen.getByText('settings.javaRuntime.remove {"size":150}')).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith('remove_java_runtimes');
  });
});
