import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/react';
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

  it('exists in English and Spanish and says who gets the files', () => {
    expect(en.publishModpack.droppedFiles.key.privacy).toMatch(/third party/i);
    expect(es.publishModpack.droppedFiles.key.privacy).toMatch(/tercero/i);
  });
});
