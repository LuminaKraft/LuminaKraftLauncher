import { describe, it, expect, vi, beforeEach } from 'vitest';
import { listen } from '@tauri-apps/api/event';
import {
  describeInstalled,
  INSTANCE_JAVA_DISTRIBUTIONS,
  instanceJavaDistribution,
  listenJavaRuntimeFailed,
  progressPercent,
  resetJavaRuntimeFailureNotice,
  totalMegabytes,
} from '../javaRuntime';
import en from '../../locales/en/common.json';
import es from '../../locales/es/common.json';

describe('Java runtime helpers', () => {
  it('computes download percentages safely', () => {
    expect(progressPercent({ downloaded: 0, total: 100 })).toBe(0);
    expect(progressPercent({ downloaded: 499, total: 1000 })).toBe(49);
    expect(progressPercent({ downloaded: 1000, total: 1000 })).toBe(100);
    expect(progressPercent({ downloaded: 5, total: 0 })).toBe(0);
    expect(progressPercent({ downloaded: 2000, total: 1000 })).toBe(100);
  });

  it('sums installed size in MB and lists runtimes by Java version', () => {
    const installed = [
      { component: 'java-runtime-delta', major: 21, release: 'jdk-21.0.13.1+2', bytes: 150 * 1024 * 1024 },
      { component: 'jre-legacy', major: 8, release: 'jdk8u514-b01', bytes: 100 * 1024 * 1024 },
    ];
    expect(totalMegabytes(installed)).toBe(250);
    expect(totalMegabytes([])).toBe(0);
    expect(describeInstalled(installed)).toBe('Java 8 (jdk8u514-b01), Java 21 (jdk-21.0.13.1+2)');
    expect(describeInstalled([{ component: 'x', major: 17, release: '', bytes: 0 }])).toBe('Java 17');
  });
});

describe('listenJavaRuntimeFailed', () => {
  let handler: (() => void) | null = null;

  beforeEach(() => {
    resetJavaRuntimeFailureNotice();
    handler = null;
    vi.mocked(listen).mockImplementation(((_event: string, h: () => void) => {
      handler = h;
      return Promise.resolve(() => {});
    }) as unknown as typeof listen);
  });

  it('notifies only the first failure of the session', async () => {
    const onFailed = vi.fn();
    await listenJavaRuntimeFailed(onFailed);
    expect(listen).toHaveBeenCalledWith('java-runtime-failed', expect.any(Function));
    handler?.();
    handler?.();
    expect(onFailed).toHaveBeenCalledTimes(1);

    // Even through a new listener (e.g. the provider remounted)
    const again = vi.fn();
    await listenJavaRuntimeFailed(again);
    handler?.();
    expect(again).not.toHaveBeenCalled();
  });
});

describe('Java runtime i18n', () => {
  it('has every key in en and es with the same placeholders', () => {
    const keys = ['temurin', 'temurinDesc', 'downloading', 'installed', 'remove', 'removeConfirm', 'busy', 'failed'];
    const placeholders = (s: string) => (s.match(/{{\w+}}/g) ?? []).sort();
    for (const key of keys) {
      const enText = (en.settings.javaRuntime as Record<string, string>)[key];
      const esText = (es.settings.javaRuntime as Record<string, string>)[key];
      expect(enText, key).toBeTruthy();
      expect(esText, key).toBeTruthy();
      expect(placeholders(esText), key).toEqual(placeholders(enText));
    }
    // The section title reuses the existing "Java" key
    expect(en.settings.java).toBe('Java');
    expect(es.settings.java).toBe('Java');
  });
});

describe('per-modpack Java distribution', () => {
  it('shows missing or unknown values as "global"', () => {
    expect(instanceJavaDistribution(undefined)).toBe('global');
    expect(instanceJavaDistribution(null)).toBe('global');
    expect(instanceJavaDistribution('graalvm')).toBe('global');
    expect(instanceJavaDistribution('temurin')).toBe('temurin');
    expect(instanceJavaDistribution('mojang')).toBe('mojang');
  });

  it('has a label in English and Spanish for every choice', () => {
    for (const locale of [en, es]) {
      const keys = (locale.settings as Record<string, unknown>).javaDistributionInstance as Record<string, string>;
      for (const key of [...INSTANCE_JAVA_DISTRIBUTIONS, 'title', 'desc']) {
        expect(keys[key], key).toBeTruthy();
      }
    }
  });
});
