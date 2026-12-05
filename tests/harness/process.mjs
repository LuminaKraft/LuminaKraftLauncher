/* global process */
import { execFile, spawn } from 'node:child_process';
import { mkdir, writeFile } from 'node:fs/promises';
import { dirname } from 'node:path';
import { setTimeout, clearTimeout } from 'node:timers';
import { promisify } from 'node:util';
import { sanitize } from './report.mjs';

const children = new Map();
const exec = promisify(execFile);
const MAX_OUTPUT = 2 * 1024 * 1024;
const allowed = new Set([
    'PATH', 'PATHEXT', 'SYSTEMROOT', 'WINDIR', 'SYSTEMDRIVE', 'COMSPEC', 'TEMP', 'TMP', 'TMPDIR',
    'USERPROFILE', 'HOME', 'APPDATA', 'LOCALAPPDATA', 'PROGRAMFILES', 'PROGRAMFILES(X86)', 'PROGRAMW6432',
    'CARGO_HOME', 'RUSTUP_HOME', 'NUMBER_OF_PROCESSORS', 'LD_LIBRARY_PATH',
]);

export function environment(overrides = {}) {
    return {
        ...Object.fromEntries(Object.entries(process.env).filter(([key]) => allowed.has(key.toUpperCase()))),
        CARGO_NET_OFFLINE: 'true', CI: 'true', NO_COLOR: '1',
        ...overrides,
    };
}

export async function terminate(child) {
    if (!child.pid || child.exitCode !== null || child.signalCode !== null) return;
    if (process.platform === 'win32') {
        await exec('taskkill.exe', ['/PID', String(child.pid), '/T', '/F'], { windowsHide: true }).catch(() => child.kill());
    } else {
        try { process.kill(-child.pid, 'SIGKILL'); } catch { child.kill(); }
    }
}

export function start(command, args, { cwd, env = environment() } = {}) {
    const child = spawn(command, args, {
        cwd, env, windowsHide: true, detached: process.platform !== 'win32', stdio: ['ignore', 'pipe', 'pipe'],
    });
    const closed = new Promise(resolve => {
        child.on('error', () => {});
        child.once('close', (code, signal) => {
            children.delete(child);
            resolve({ code, signal });
        });
    });
    children.set(child, closed);
    return { child, closed };
}

export async function stopAll() {
    await Promise.all([...children].map(async ([child, closed]) => {
        await terminate(child);
        await closed;
    }));
}

export async function run(command, args, { cwd, env, timeoutMs = 120000, evidence } = {}) {
    const started = Date.now();
    const { child, closed } = start(command, args, { cwd, env });
    let stdout = '';
    let stderr = '';
    let interrupted = false;
    child.stdout.on('data', chunk => { stdout = (stdout + chunk.toString()).slice(-MAX_OUTPUT); });
    child.stderr.on('data', chunk => { stderr = (stderr + chunk.toString()).slice(-MAX_OUTPUT); });
    child.on('error', error => { stderr += error.message; });
    const timer = setTimeout(() => {
        interrupted = true;
        void terminate(child);
    }, timeoutMs);
    try {
        const { code, signal } = await closed;
        if (evidence) {
            await mkdir(dirname(evidence), { recursive: true });
            await writeFile(evidence, sanitize(`${stdout}\n${stderr}`));
        }
        return { code, signal, interrupted, stdout, stderr, durationMs: Date.now() - started };
    } finally { clearTimeout(timer); }
}
