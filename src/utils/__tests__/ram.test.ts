import { describe, it, expect } from 'vitest';
import { automaticRamMb, ramExceedsSystem } from '../ram';

const GB = 1024 * 1024 * 1024;

describe('automaticRamMb', () => {
  it('uses half of the PC memory, rounded to 512 MB', () => {
    expect(automaticRamMb(8 * GB)).toBe(4096);
    expect(automaticRamMb(12 * GB)).toBe(6144);
    expect(automaticRamMb(7.8 * GB)).toBe(3584);
  });

  it('stays between 2 GB and 8 GB', () => {
    expect(automaticRamMb(4 * GB)).toBe(2048);
    expect(automaticRamMb(2 * GB)).toBe(2048);
    expect(automaticRamMb(64 * GB)).toBe(8192);
  });

  it('falls back to 4 GB when the memory is unknown', () => {
    expect(automaticRamMb(0)).toBe(4096);
    expect(automaticRamMb(NaN)).toBe(4096);
  });
});

describe('ramExceedsSystem', () => {
  it('warns when the choice leaves less than 1.5 GB for the system', () => {
    expect(ramExceedsSystem(4096, 4 * GB)).toBe(true);
    expect(ramExceedsSystem(2048, 4 * GB)).toBe(false);
    expect(ramExceedsSystem(8192, 16 * GB)).toBe(false);
    expect(ramExceedsSystem(8192, 0)).toBe(false);
  });
});
