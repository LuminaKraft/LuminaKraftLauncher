import { describe, expect, it, vi } from 'vitest';
import { publishVersion } from './publishVersion';

const current = { version: '1.0.0', recommendedRam: null };
const next = { version: '1.1.0', recommendedRam: 8192 };
const ok = { success: true };
const refused = { success: false, error: 'refused' };

const steps = () => ({
  readCurrent: vi.fn().mockResolvedValue(current),
  save: vi.fn().mockResolvedValue(ok),
  upload: vi.fn().mockResolvedValue('file'),
});

describe('publishVersion', () => {
  it('saves the version, then uploads', async () => {
    const s = steps();
    await expect(publishVersion(s, next)).resolves.toEqual({ status: 'uploaded', upload: 'file' });
    expect(s.save).toHaveBeenCalledTimes(1);
  });

  it('does not upload when the version could not be saved', async () => {
    const s = steps();
    s.save.mockResolvedValue(refused);
    expect((await publishVersion(s, next)).status).toBe('not-started');
    expect(s.upload).not.toHaveBeenCalled();
  });

  it('puts the previous version and RAM back when the upload fails', async () => {
    const s = steps();
    s.upload.mockRejectedValue(new Error('network'));
    expect((await publishVersion(s, next)).status).toBe('reverted');
    expect(s.save).toHaveBeenLastCalledWith({ version: '1.0.0', recommendedRam: null });
  });

  it('leaves the RAM alone when the new version did not set it', async () => {
    const s = steps();
    s.upload.mockRejectedValue(new Error('network'));
    await publishVersion(s, { version: '1.1.0' });
    expect(s.save).toHaveBeenLastCalledWith({ version: '1.0.0' });
  });

  it('says so when the previous version cannot be restored', async () => {
    const s = steps();
    s.upload.mockRejectedValue(new Error('network'));
    s.save.mockResolvedValueOnce(ok).mockResolvedValueOnce(refused);
    expect((await publishVersion(s, next)).status).toBe('revert-failed');
  });
});
