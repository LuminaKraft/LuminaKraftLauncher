#!/usr/bin/env node

import { spawn } from 'child_process';
import { fileURLToPath } from 'url';
import path from 'path';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
// The project's own Tauri CLI, run with this Node. Spawning `npx` without a shell fails
// on Windows (spawn npx ENOENT: it is npx.cmd), and a shell is not needed this way.
const tauriCli = path.join(root, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');

async function runCommand(command, args = []) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      stdio: 'inherit',
      cwd: root,
    });

    child.on('close', (code) => {
      if (code === 0) {
        resolve();
      } else {
        reject(new Error(`Command failed with code ${code}`));
      }
    });

    child.on('error', (error) => {
      reject(error);
    });
  });
}

async function main() {
  try {
    console.log('🚀 Starting Tauri build process...');

    // Check Linux dependencies first
    console.log('🔍 Checking Linux dependencies...');
    await runCommand(process.execPath, ['scripts/check-linux-deps.js']);

    // Run Tauri build (extra arguments are passed through, e.g. -- --debug)
    console.log('🔨 Running Tauri build...');
    await runCommand(process.execPath, [tauriCli, 'build', ...process.argv.slice(2)]);

    console.log('✅ Build completed successfully!');

  } catch (error) {
    console.error('❌ Build failed:', error.message);
    process.exit(1);
  }
}

main();