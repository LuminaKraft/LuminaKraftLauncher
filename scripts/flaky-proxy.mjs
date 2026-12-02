#!/usr/bin/env node
// HTTPS proxy (CONNECT) that degrades the connection, to test downloads without Clumsy or tc netem.
// It works above TCP, so it is an approximation of a bad Wi-Fi, not a packet-level simulation:
//   - latency: every new tunnel waits `--latency` ms of round trip (3 round trips to open: TCP + TLS)
//   - loss:    each ~1460-byte "packet" is lost with probability `--loss`; every loss delays the data by
//              about one round trip (`--latency`), and 5 % of losses are a 1 s retransmission timeout
//   - cuts:    every `--cut-every` s the network goes down for `--cut-for` s. `--mode stall` holds all
//              bytes and new tunnels until it comes back (what Clumsy's 100 % drop does); `--mode reset`
//              kills every open tunnel and refuses new ones (a Wi-Fi reconnect or a NAT that forgot us)
//
// Use it with the launcher's tests:  HTTPS_PROXY=http://127.0.0.1:8899 cargo test e2e_measure -- --ignored
//   node scripts/flaky-proxy.mjs --mode reset --loss 0.02 --latency 100 --cut-every 45 --cut-for 10
import http from 'node:http';
import net from 'node:net';
import { Transform } from 'node:stream';

const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => (a.startsWith('--') ? [...acc, [a.slice(2), all[i + 1]]] : acc), []),
);
const port = Number(args.port ?? 8899);
const mode = args.mode ?? 'stall'; // stall | reset
const latency = Number(args.latency ?? 100); // ms per round trip
const loss = Number(args.loss ?? 0.02);
const cutEvery = Number(args['cut-every'] ?? 45) * 1000;
const cutFor = Number(args['cut-for'] ?? 10) * 1000;
const start = Date.now();
const stats = { tunnels: 0, refused: 0, upstreamErrors: 0, killed: 0, bytes: 0, lossDelayMs: 0, stallMs: 0 };
const log = (msg) => console.error(`[${Math.round((Date.now() - start) / 1000)}s] ${msg}`);

// The network is down during the last `cutFor` ms of each `cutEvery` cycle (a clean start first)
const downUntil = () => {
  const t = (Date.now() - start) % cutEvery;
  return cutEvery > 0 && t >= cutEvery - cutFor ? Date.now() + (cutEvery - t) : 0;
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const open = new Set();

function degrade() {
  return new Transform({
    async transform(chunk, _enc, cb) {
      let delay = 0;
      const packets = Math.ceil(chunk.length / 1460);
      for (let i = 0; i < packets; i++) {
        if (Math.random() < loss) delay += Math.random() < 0.05 ? 1000 : latency;
      }
      stats.lossDelayMs += delay;
      if (delay) await sleep(delay);
      const down = downUntil();
      if (down && mode === 'stall') {
        stats.stallMs += down - Date.now();
        await sleep(down - Date.now());
      }
      stats.bytes += chunk.length;
      cb(null, chunk);
    },
  });
}

const server = http.createServer((_req, res) => {
  res.writeHead(501).end('CONNECT only');
});

server.on('connect', async (req, client, head) => {
  const [host, p] = req.url.split(':');
  const down = downUntil();
  if (down && mode === 'reset') {
    stats.refused++;
    log(`refused ${req.url} (network down)`);
    client.destroy();
    return;
  }
  if (down) await sleep(down - Date.now());
  await sleep(latency * 3);
  const upstream = net.connect(Number(p) || 443, host, () => {
    stats.tunnels++;
    client.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    if (head.length) upstream.write(head);
    client.pipe(degrade()).pipe(upstream);
    upstream.pipe(degrade()).pipe(client);
  });
  const pair = { client, upstream };
  open.add(pair);
  upstream.on('error', (e) => {
    if (!upstream.connecting) return;
    stats.upstreamErrors++;
    log(`upstream error for ${req.url}: ${e.code || e.message}`);
  });
  const close = () => {
    open.delete(pair);
    client.destroy();
    upstream.destroy();
  };
  client.on('error', close).on('close', close);
  upstream.on('error', close).on('close', close);
});

if (mode === 'reset' && cutEvery > 0) {
  setInterval(() => {
    if (downUntil() && open.size) {
      for (const { client, upstream } of open) {
        stats.killed++;
        client.destroy();
        upstream.destroy();
      }
      open.clear();
    }
  }, 250);
}

server.listen(port, '127.0.0.1', () =>
  console.error(`flaky proxy on :${port} mode=${mode} latency=${latency}ms loss=${loss} cut=${cutFor / 1000}s every ${cutEvery / 1000}s`),
);
setInterval(() => log('STATS ' + JSON.stringify({ ...stats, open: open.size })), 30000).unref();
const report = () => {
  console.error('STATS ' + JSON.stringify(stats));
  process.exit(0);
};
process.on('SIGINT', report);
process.on('SIGTERM', report);
