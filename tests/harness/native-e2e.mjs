/* global process, fetch, WebSocket, Buffer, AbortSignal */
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { createServer as tcpServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout, clearTimeout } from 'node:timers';
import { URL } from 'node:url';
import { createServer } from 'vite';
import react from '@vitejs/plugin-react';
import { assertLoopbackOnly, rustArtifact } from './native-build.mjs';
import { environment, run, start, terminate } from './process.mjs';
import { sanitize } from './report.mjs';

const MARKER = 'LK_LOCAL_TEST_HARNESS_V1';
const journal = 'utils::install_journal::tests::interruption_child';
const now = () => Date.now();

async function poll(callback, description, ms = 10000) {
    const deadline = now() + ms;
    do {
        const found = await callback();
        if (found) return found;
        await new Promise(resolve => setTimeout(resolve, 40));
    } while (now() < deadline);
    throw new Error(`Timed out: ${description}`);
}

async function debuggingPort() {
    const socket = tcpServer();
    await new Promise((resolve, reject) => {
        socket.once('error', reject);
        socket.listen(0, '127.0.0.1', resolve);
    });
    const { port } = socket.address();
    await new Promise(resolve => socket.close(resolve));
    return port;
}

async function ownsDebugPort(port, pid) {
    const query = `$ErrorActionPreference='Stop'; $entry = Get-NetTCPConnection -State Listen -LocalPort ${port} | Select-Object -First 1; if ($entry.LocalAddress -ne '127.0.0.1') { exit 3 }; $ancestor = $entry.OwningProcess; for ($steps=0; $steps -lt 12 -and $ancestor -gt 0; $steps++) { if ($ancestor -eq ${pid}) { exit 0 }; $ancestor = (Get-CimInstance Win32_Process -Filter "ProcessId=$ancestor").ParentProcessId }; exit 4`;
    const result = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', query], { timeoutMs: 12000 });
    return result.code === 0;
}

async function connect(url, origin) {
    const socket = new WebSocket(url);
    await new Promise((resolve, reject) => {
        const timer = setTimeout(() => { socket.close(); reject(new Error('CDP connection timeout')); }, 5000);
        socket.addEventListener('open', () => { clearTimeout(timer); resolve(); }, { once: true });
        socket.addEventListener('error', () => { clearTimeout(timer); reject(new Error('CDP connection failed')); }, { once: true });
    });
    let counter = 0;
    const requests = new Map();
    const call = (method, params = {}) => new Promise((resolve, reject) => {
        const id = ++counter;
        const timer = setTimeout(() => { requests.delete(id); reject(new Error(`CDP timeout: ${method}`)); }, 5000);
        requests.set(id, { resolve, reject, timer });
        socket.send(JSON.stringify({ id, method, params }));
    });
    socket.addEventListener('message', ({ data }) => {
        const msg = JSON.parse(String(data));
        if (msg.id && requests.has(msg.id)) {
            const entry = requests.get(msg.id);
            requests.delete(msg.id);
            clearTimeout(entry.timer);
            if (msg.error) entry.reject(new Error(msg.error.message));
            else entry.resolve(msg.result);
        } else if (msg.method === 'Fetch.requestPaused') {
            const { request, requestId } = msg.params;
            const target = new URL(request.url);
            const allowed = [origin, 'http://ipc.localhost'].includes(target.origin);
            void call(allowed ? 'Fetch.continueRequest' : 'Fetch.failRequest', {
                requestId, ...(!allowed ? { errorReason: 'BlockedByClient' } : {}),
            }).catch(() => {});
        }
    });
    await call('Fetch.enable', { patterns: [{ urlPattern: '*' }] });
    return {
        call,
        close: () => socket.close(),
        evaluate: async expression => {
            const reply = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
            if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description ?? 'Fixture evaluation failed');
            return reply.result?.value;
        },
    };
}

async function seed(root, id, version) {
    const directory = join(root, 'instances', id);
    await mkdir(join(directory, 'mods'), { recursive: true });
    await mkdir(join(directory, 'saves', 'world'), { recursive: true });
    await writeFile(join(directory, 'mods', 'game.jar'), 'original mod');
    await writeFile(join(directory, 'saves', 'world', 'level.dat'), 'original world');
    await writeFile(join(directory, 'instance.json'), JSON.stringify({
        id, name: id, version, installedAt: '', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.4.0',
    }));
}

export async function nativeE2E(cwd, folder) {
    const startTime = now();
    const evidence = 'native.json';
    const checked = [];
    const screenshots = [];
    const finish = async (result, errors = []) => {
        await writeFile(join(folder, evidence), JSON.stringify({ result, checked, screenshots, errors: errors.map(sanitize) }, null, 2));
        return { result, evidence, errors, durationMs: now() - startTime };
    };
    try { await assertLoopbackOnly(); } catch (error) {
        return finish('UNVERIFIED', [error.message]);
    }
    const root = await mkdtemp(join(tmpdir(), 'lk-harness-'));
    const nonce = randomUUID();
    let vite, app, child, cdp;
    const logs = [];
    const observe = ({ child, closed }) => {
        child.stdout.on('data', data => { if (logs.length < 1500) logs.push(String(data)); });
        child.stderr.on('data', data => { if (logs.length < 1500) logs.push(String(data)); });
        return { child, closed };
    };
    try {
        const executable = await rustArtifact({ cwd, target: join(folder, 'libtest'), test: true, evidence: join(folder, 'native-compile.log') });
        await writeFile(join(root, '.lk-test-owner'), `${MARKER}:${nonce}`);
        await seed(root, 'fixture', '1');
        await seed(root, 'second', '1');
        const procEnv = environment({ LK_HARNESS_CHILD: nonce, LK_HARNESS_ROOT: root });
        const preflight = await run(executable, ['--exact', 'harness_e2e::harness_native_window', '--ignored'], {
            cwd, env: environment(), evidence: join(folder, 'native-negative.log'),
        });
        assert.ok(preflight.code !== 0 && !preflight.interrupted
            && (preflight.stdout + preflight.stderr).includes('Run through the isolated Tauri harness'),
        'The native executable must reject direct invocation without a fixture');
        const isolatedEnv = await mkdtemp(join(root, 'env-'));
        // Vite includes ambient VITE_ variables even with an empty envDir.
        // This driver is a dedicated CLI process, so clear them before starting it.
        for (const name of Object.keys(process.env)) {
            if (name.toUpperCase().startsWith('VITE_')) delete process.env[name];
        }
        const config = {
            configFile: false, root: cwd, envDir: isolatedEnv, plugins: [react()],
            define: {
                'import.meta.env.VITE_SUPABASE_URL': JSON.stringify('http://127.0.0.1:9'),
                'import.meta.env.VITE_SUPABASE_ANON_KEY': JSON.stringify('synthetic-fixture'),
            },
            server: {
                host: '127.0.0.1', port: 0, strictPort: true, hmr: false, watch: null,
                fs: { deny: ['.env', '.env.*', '**/.env*', '**/*.pem', '**/*.key', '**/.git/**'] },
                headers: {
                    'Content-Security-Policy': "default-src 'self'; script-src 'self' 'unsafe-inline'; connect-src 'self' http://ipc.localhost; img-src 'self' data:; style-src 'self' 'unsafe-inline'",
                },
            },
        };
        vite = await createServer(config);
        await vite.listen();
        const { port } = vite.httpServer.address();
        const origin = `http://127.0.0.1:${port}`;
        const debugPort = await debuggingPort();
        try { await assertLoopbackOnly(); } catch (error) {
            return finish('UNVERIFIED', [error.message]);
        }
        app = observe(start(executable, ['--exact', 'harness_e2e::harness_native_window', '--ignored', '--nocapture'], {
            cwd, env: { ...procEnv, LK_HARNESS_UI_PORT: String(port), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
                `--remote-debugging-port=${debugPort} --remote-debugging-address=127.0.0.1 --disable-background-networking` },
        }));
        assert.ok(app.child.pid, 'Native fixture process could not start');
        await poll(() => ownsDebugPort(debugPort, app.child.pid), 'fixture owns its local CDP port');
        const tab = await poll(async () => {
            try {
                const res = await fetch(`http://127.0.0.1:${debugPort}/json/list`, { signal: AbortSignal.timeout(500) });
                return (await res.json()).find(item => item.type === 'page' && item.url === 'about:blank');
            } catch { return false; }
        }, 'isolated native webview');
        assert.equal(new URL(tab.webSocketDebuggerUrl).host, `127.0.0.1:${debugPort}`);
        cdp = await connect(tab.webSocketDebuggerUrl, origin);
        await cdp.call('Page.navigate', { url: `${origin}/tests/harness/fixture.html` });
        assert.equal(await poll(() => cdp.evaluate('window.fixture?.identity'), 'native identity'), `${MARKER}:${nonce}`);
        assert.ok((await stat(join(root, 'webview'))).isDirectory(), 'Expected throwaway WebView2 profile');
        const blocked = await cdp.evaluate("fetch('http://127.0.0.1:9/blocked').then(() => false, () => true)");
        assert.equal(blocked, true);
        child = observe(start(executable, ['--exact', journal, '--nocapture'], {
            cwd, env: { ...procEnv, LK_TEST_JOURNAL_ROOT: root, LK_TEST_JOURNAL_LIVE: 'instances/fixture', LK_TEST_JOURNAL_STEP: 'backup' },
        }));
        await poll(() => stat(join(root, 'checkpoint')).then(() => true, () => false), 'real publication checkpoint');
        await seed(root, 'second', '2');
        await cdp.evaluate("document.getElementById('install-fixture').click(); document.getElementById('install-second').click()");
        await poll(() => cdp.evaluate("document.getElementById('second-state').textContent === 'installed'"), 'pack B installed through real status');
        assert.equal(await cdp.evaluate('window.fixture.verifyRead()'), 'installed');
        checked.push('Native IPC for B while the real journal for A is paused; completion UI injected');
        for (const locale of ['en', 'es']) {
            await cdp.evaluate(`window.fixture.setLocale(${JSON.stringify(locale)})`);
            const translations = JSON.parse(await readFile(join(cwd, 'src', 'locales', locale, 'common.json'), 'utf8'));
            for (const [reason, message] of [
                ['CF_CDN_UNAUTHORIZED', translations.errors.reason.curseforgeCdnDenied],
                ['INSTANCE_RECOVERY_REQUIRED: ' + JSON.stringify('fixture/backups'), translations.errors.reason.instanceRecoveryRequiredPath.replace('{{path}}', 'fixture/backups')],
            ]) {
                await cdp.evaluate(`window.fixture.reject(${JSON.stringify(reason)})`);
                await poll(() => cdp.evaluate(`document.body.textContent.includes(${JSON.stringify(message)})`), `visible ${locale} notice`);
                const image = await cdp.call('Page.captureScreenshot', { format: 'png' });
                const screenshot = `${locale}-${reason.split(':')[0]}.png`;
                await writeFile(join(folder, screenshot), Buffer.from(image.data, 'base64'));
                screenshots.push(screenshot);
                await cdp.evaluate("document.getElementById('install-fixture').click()");
            }
        }
        checked.push('ES/EN CDN denial and recovery path with injected results; real WebView');
        await terminate(child.child);
        await child.closed;
        child = null;
        const restored = await run(executable, ['--exact', journal], {
            cwd, env: { ...procEnv, LK_TEST_JOURNAL_ROOT: root, LK_TEST_JOURNAL_STEP: 'restore' },
            evidence: join(folder, 'native-recovery.log'),
        });
        assert.equal(restored.code, 0);
        assert.equal(await readFile(join(root, 'instances', 'fixture', 'saves', 'world', 'level.dat'), 'utf8'), 'original world');
        assert.equal(await readFile(join(root, 'instances', 'fixture', 'mods', 'game.jar'), 'utf8'), 'original mod');
        return finish('PASS');
    } catch (error) {
        return finish('FAIL', [error.message]);
    } finally {
        cdp?.close();
        for (const proc of [child, app]) {
            if (proc) {
                await terminate(proc.child);
                await proc.closed;
            }
        }
        await vite?.close();
        await writeFile(join(folder, 'native-process.log'), sanitize(logs.join('')));
        await rm(root, { force: true, recursive: true, maxRetries: 3 });
    }
}
