import { describe, expect, it } from 'vitest';
import es from '../../locales/es/common.json';
import en from '../../locales/en/common.json';
import { translateInstallPolicyError } from '../backendMessages';

const t = (key: string, values?: Record<string, unknown>) => `${key} ${JSON.stringify(values ?? {})}`;
const translate = (message: string) => translateInstallPolicyError(new Error(message), t as never);

describe('install rejection messages', () => {
  it.each([
    ['INSTALL_FILE_CONFLICT: ["mods/a.jar"]', 'installFileConflict'],
    ['INSTALL_FILE_CONFLICT: ["mods/a.jar"] reason=inventory', 'inventoryUntrusted'],
    ['INSTALL_FILE_CONFLICT: ["mods/a.jar"] reason=repair', 'repairIncomplete'],
    ['INSTANCE_OPTIONAL_FILE_UNRESOLVED: could not obtain optional files ["x"], so mods/old.jar cannot be retired safely', 'optionalFileUnresolved'],
    ['INSTANCE_REQUIRED_FILE_MISSING: mods/a.jar', 'requiredFileMissing'],
  ])('%s', (error, key) => {
    const message = translate(`Failed to install modpack: ${error}`);
    expect(message).toContain(`errors.reason.${key} `);
    expect(message).toMatch(/mods\/(a|old)\.jar/);
    for (const locale of [es, en]) {
      expect(locale.errors.reason).toHaveProperty(key);
    }
  });

  it('names the file instead of showing the CurseForge failure record', () => {
    const record = JSON.stringify({ error: 'HTTP 404', fileId: 50, fileName: 'cf50.jar', url: 'http://x/50' });
    expect(translate(`INSTANCE_REQUIRED_FILE_MISSING: ${record}`)).toBe(
      'errors.reason.requiredFileMissing {"path":"cf50.jar"}',
    );
  });

  it('keeps both locales for the kept-files notice', () => {
    expect(es.modpacks.modifiedFilesKept).toContain('{{files}}');
    expect(en.modpacks.modifiedFilesKept).toContain('{{files}}');
  });
});
