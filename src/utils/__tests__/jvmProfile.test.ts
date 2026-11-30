import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { listenJvmProfileFallback, resetJvmProfileFallbackNotices, JVM_PROFILES, turnOffInstanceJvmProfile } from '../jvmProfile';
import { matchKnownError } from '../knownErrors';
import en from '../../locales/en/common.json';
import es from '../../locales/es/common.json';

type Handler = (_event: { payload: unknown }) => void;
const handlers: Record<string, Handler> = {};

beforeEach(() => {
  resetJvmProfileFallbackNotices();
  for (const key of Object.keys(handlers)) delete handlers[key];
  vi.mocked(listen).mockImplementation(((event: string, handler: Handler) => {
    handlers[event] = handler;
    return Promise.resolve(() => { delete handlers[event]; });
  }) as unknown as typeof listen);
});

describe('listenJvmProfileFallback', () => {
  it('listens to the per-modpack event', async () => {
    await listenJvmProfileFallback('pack-a', vi.fn());
    expect(listen).toHaveBeenCalledWith('jvm-profile-fallback-pack-a', expect.any(Function));
  });

  it('opens the dialog once per session and modpack', async () => {
    const onFallback = vi.fn();
    await listenJvmProfileFallback('pack-a', onFallback);
    const payload = { profile: 'high', stderr: ['Unrecognized VM option \'UseZGC\'', 'Error: Could not create the Java Virtual Machine.'] };

    handlers['jvm-profile-fallback-pack-a']({ payload });
    handlers['jvm-profile-fallback-pack-a']({ payload });
    expect(onFallback).toHaveBeenCalledTimes(1);
    expect(onFallback).toHaveBeenCalledWith(
      'Profile: high\nUnrecognized VM option \'UseZGC\'\nError: Could not create the Java Virtual Machine.',
    );

    // A later launch of the same modpack (new listener) stays silent too
    const again = vi.fn();
    await listenJvmProfileFallback('pack-a', again);
    handlers['jvm-profile-fallback-pack-a']({ payload });
    expect(again).not.toHaveBeenCalled();

    // Another modpack still gets its own notice
    const other = vi.fn();
    await listenJvmProfileFallback('pack-b', other);
    handlers['jvm-profile-fallback-pack-b']({ payload });
    expect(other).toHaveBeenCalledTimes(1);
  });

  it('tolerates a malformed payload', async () => {
    const onFallback = vi.fn();
    await listenJvmProfileFallback('pack-c', onFallback);
    handlers['jvm-profile-fallback-pack-c']({ payload: null });
    expect(onFallback).toHaveBeenCalledWith('');
  });
});

describe('crash_jvm_args known error', () => {
  it('is recognised from crash_cause:jvm_args', () => {
    const known = matchKnownError('crash_cause:jvm_args');
    expect(known?.id).toBe('crash_jvm_args');
    expect(known?.en.title).toBeTruthy();
    expect(known?.es.title).toBeTruthy();
    expect(known?.canRetry).toBe(false);
  });
});

describe('Java profile i18n', () => {
  it('has a label for every profile and the global option in en and es', () => {
    for (const locale of [en, es]) {
      const keys = locale.settings.jvmProfile as Record<string, string>;
      for (const profile of [...JVM_PROFILES, 'global', 'title', 'desc']) {
        expect(keys[profile], profile).toBeTruthy();
      }
    }
    expect(JVM_PROFILES).toEqual(['off', 'low', 'balanced', 'high']);
  });
});

describe('turnOffInstanceJvmProfile', () => {
  it('turns the profile off only for that modpack', async () => {
    vi.mocked(invoke).mockResolvedValueOnce(undefined);
    await turnOffInstanceJvmProfile('pack-a');
    expect(invoke).toHaveBeenCalledWith('update_instance_jvm_settings', { modpackId: 'pack-a', jvmProfile: 'off' });
  });
});
