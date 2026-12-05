import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

if (process.platform === 'win32') {
  const script = fileURLToPath(new URL('./prepare-webview2.ps1', import.meta.url));
  const systemPowerShell = join(process.env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0');
  const result = spawnSync(join(systemPowerShell, 'powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-File', script],
    { stdio: 'inherit', env: { ...process.env, PSModulePath: join(systemPowerShell, 'Modules') } });
  if (result.error) throw result.error;
  process.exitCode = result.status ?? 1;
}
