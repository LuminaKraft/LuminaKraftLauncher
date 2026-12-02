import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import DroppedFilesPanel from '../DroppedFilesPanel';
import en from '../../../locales/en/common.json';
import es from '../../../locales/es/common.json';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));

const scanFile = vi.fn();
const hasKey = vi.fn();
vi.mock('../../../utils/virusTotal', () => ({
  hasVirusTotalKey: () => hasKey(),
  saveVirusTotalKey: vi.fn(),
  clearVirusTotalKey: vi.fn(),
  scanFile: (...args: unknown[]) => scanFile(...args),
}));

const file = { path: 'mods/a.jar', file: new File(['x'], 'a.jar'), selected: true };
const props = {
  files: [file], onFilesChange: vi.fn(), scans: {}, onScansChange: vi.fn(),
  protectedMode: false, hasArchive: false, onCreateZip: vi.fn(), onClear: vi.fn(),
};

describe('DroppedFilesPanel: VirusTotal privacy notice', () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    scanFile.mockReset();
    hasKey.mockReset();
  });

  it('shows the notice with no key saved, before anything can be uploaded', async () => {
    hasKey.mockResolvedValue(false);
    render(<DroppedFilesPanel {...props} />);
    expect(screen.getByRole('note')).toHaveTextContent('publishModpack.droppedFiles.key.privacy');
    expect(scanFile).not.toHaveBeenCalled();
  });

  it('keeps showing it once a key is saved', async () => {
    hasKey.mockResolvedValue(true);
    render(<DroppedFilesPanel {...props} />);
    expect(await screen.findByText('publishModpack.droppedFiles.key.saved')).toBeInTheDocument();
    expect(screen.getByRole('note')).toBeInTheDocument();
  });

  it('sends nothing in protected mode until the notice is accepted, then scans', async () => {
    hasKey.mockResolvedValue(true);
    scanFile.mockResolvedValue({ status: 'clean' });
    render(<DroppedFilesPanel {...props} protectedMode />);
    await screen.findByText('publishModpack.droppedFiles.key.saved');
    expect(scanFile).not.toHaveBeenCalled();

    fireEvent.click(screen.getByText('publishModpack.droppedFiles.key.privacyAccept'));
    await waitFor(() => expect(scanFile).toHaveBeenCalledTimes(1));
    expect(localStorage.setItem).toHaveBeenCalledWith('luminakraft:vt-privacy-accepted', '1');
  });

  it('does not ask again once accepted', async () => {
    localStorage.setItem('luminakraft:vt-privacy-accepted', '1');
    hasKey.mockResolvedValue(true);
    scanFile.mockResolvedValue({ status: 'clean' });
    render(<DroppedFilesPanel {...props} protectedMode />);
    await waitFor(() => expect(scanFile).toHaveBeenCalledTimes(1));
    expect(screen.queryByText('publishModpack.droppedFiles.key.privacyAccept')).not.toBeInTheDocument();
  });

  it('links to the privacy policy in the page language', async () => {
    hasKey.mockResolvedValue(false);
    vi.mocked(invoke).mockResolvedValue(undefined);
    render(<DroppedFilesPanel {...props} />);
    fireEvent.click(screen.getByText('publishModpack.droppedFiles.key.privacyLink'));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('open_url', { url: 'https://luminakraft.com/en/privacy' }));
  });

  it('exists in English and Spanish and says who gets the files', () => {
    expect(en.publishModpack.droppedFiles.key.privacy).toMatch(/third party/i);
    expect(es.publishModpack.droppedFiles.key.privacy).toMatch(/tercero/i);
  });
});
