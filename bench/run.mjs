// Flux vs Chrome vs Brave benchmark. See README.md. Usage: node run.mjs [--only chrome,brave,flux] [--runs 5]
import { spawn, execFileSync } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, '..');
const arg = (n, d) => { const i = process.argv.indexOf('--' + n); return i > 0 ? process.argv[i + 1] : d; };
const RUNS = +arg('runs', 5), MEM_RUNS = 3, PORT = 8791, CDP_PORT = 9333;
const ONLY = arg('only', 'chrome,brave,flux').split(',');
const TMP = fs.mkdtempSync(path.join(process.env.BENCH_TMP || os.tmpdir(), 'dlbench-'));
const PS = (file, ...a) => execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(HERE, file), ...a], { encoding: 'utf8' }).trim();
const median = (a) => { a = a.filter((x) => x != null).sort((x, y) => x - y); return a.length ? a[Math.floor(a.length / 2)] : null; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const rows = [];
const add = (browser, task, value, runs, notes) => { rows.push({ browser, task, value, runs, notes }); console.log(browser, '|', task, '|', value, '|', runs, '|', notes); };
const fmt = (v, u = 'ms') => (v == null ? 'not measured' : `${Math.round(v * 10) / 10} ${u}`);

// ---- test site ----
const SITE = path.join(HERE, 'site'); fs.mkdirSync(SITE, { recursive: true });
fs.writeFileSync(path.join(SITE, 'index.html'), '<!doctype html><title>index</title><h1>Bench index</h1>' + '<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit.</p>'.repeat(20));
fs.writeFileSync(path.join(SITE, 'heavy.html'), '<!doctype html><title>heavy</title><body>' + Array.from({ length: 1000 }, (_, i) => `<div class="r"><span>${i}</span><b>x</b><i>y</i><u>z</u></div>`).join('') + '</body>'); // 1000*5 = 5000 nodes
// 2 MB incompressible image (BMP-less: raw random bytes served as image/png is not valid; use a real uncompressed BMP).
{ const w = 900, h = 760, row = w * 3, size = 54 + row * h, b = Buffer.alloc(size);
  b.write('BM'); b.writeUInt32LE(size, 2); b.writeUInt32LE(54, 10); b.writeUInt32LE(40, 14); b.writeInt32LE(w, 18); b.writeInt32LE(h, 22); b.writeUInt16LE(1, 26); b.writeUInt16LE(24, 28);
  for (let i = 54; i < size; i++) b[i] = (i * 2654435761) >>> 24;
  fs.writeFileSync(path.join(SITE, 'img.bmp'), b);
  fs.writeFileSync(path.join(SITE, 'image.html'), '<!doctype html><title>image</title><img src="img.bmp?v=' + Date.now() + '" width="450">'); }
const mime = { '.html': 'text/html', '.bmp': 'image/bmp' };
const server = http.createServer((q, s) => {
  const f = path.join(SITE, path.basename(new URL(q.url, 'http://x').pathname));
  if (!fs.existsSync(f) || fs.statSync(f).isDirectory()) { s.writeHead(404).end(); return; }
  s.writeHead(200, { 'content-type': mime[path.extname(f)] || 'application/octet-stream', 'cache-control': 'no-store' }); fs.createReadStream(f).pipe(s);
}).listen(PORT, '127.0.0.1');
const URLS = { index: 'index.html', heavy: 'heavy.html', image: 'image.html' };
const u = (n, v) => `http://127.0.0.1:${PORT}/${URLS[n]}?r=${v}`;

// ---- Chromium (Chrome, Brave) ----
async function chromiumBench(name, exe) {
  const base = ['--no-first-run', '--no-default-browser-check', '--disable-sync', '--disable-background-networking', `--remote-debugging-port=${CDP_PORT}`];
  const fresh = (tag) => { const d = path.join(TMP, `${name}-${tag}-${Math.random().toString(36).slice(2, 7)}`); fs.mkdirSync(d, { recursive: true }); return d; };
  const q = (s) => `"${s}"`;
  // 1. cold start (+ idle memory), RUNS fresh profiles
  const cs = [], idle = [];
  for (let i = 0; i < RUNS; i++) {
    try { const r = JSON.parse(PS('coldstart.ps1', '-Exe', exe, '-ArgLine', [...base, `--user-data-dir=${q(fresh('cold'))}`, 'about:blank'].join(' '), '-HoldMs', '2000'));
      if (r.windowMs != null) cs.push(r.windowMs); if (r.idleMb != null) idle.push(r.idleMb); else console.log(name, 'cold run', i, 'no window', JSON.stringify(r)); } catch (e) { console.log(name, 'cold fail', String(e).slice(0, 200)); }
    await sleep(1000);
  }
  add(name, 'Cold start to visible window', cs.length ? fmt(median(cs)) : 'FAILED', `${cs.length}/${RUNS}`, 'Median. Start-Process to Process.MainWindowHandle != 0, 5 ms polling, fresh temp profile, about:blank. Includes first-run profile creation.');
  add(name, 'Idle memory after start', fmt(median(idle), 'MB'), `${idle.length}/${RUNS}`, 'Process-tree working set 2 s after window appears (WorkingSetSize summed over descendants; shared pages double-counted).');

  // 2-4 in one session, driven over CDP; browser spawned by us so we know the pid.
  const ud = fresh('sess');
  const child = spawn(exe, [...base, `--user-data-dir=${ud}`, 'about:blank'], { stdio: 'ignore' });
  try {
    let br; for (let i = 0; i < 100 && !br; i++) { try { br = await chromium.connectOverCDP(`http://127.0.0.1:${CDP_PORT}`); } catch { await sleep(200); } }
    if (!br) throw new Error('CDP connect failed');
    const ctx = br.contexts()[0]; const page = ctx.pages()[0] || await ctx.newPage();
    // 2. page load
    for (const n of Object.keys(URLS)) {
      const v = [];
      for (let i = 0; i < RUNS; i++) {
        await page.goto('about:blank');
        await page.goto(u(n, `L${i}`), { waitUntil: 'load' });
        v.push(await page.evaluate(() => { const t = performance.getEntriesByType('navigation')[0]; return t.loadEventEnd - t.startTime; }));
      }
      add(name, `Page load: ${n}`, fmt(median(v)), `${v.length}/${RUNS}`, 'Median of Navigation Timing loadEventEnd - startTime via CDP; localhost, no-store, unique query per run.');
    }
    // 3. tab switch
    const base0 = JSON.parse(PS('proctree.ps1', '-RootPid', String(child.pid))).mb;
    const pages = [page];
    for (let i = 0; i < 9; i++) pages.push(await ctx.newPage());
    const tabs = [];
    for (let i = 0; i < 10; i++) { await pages[i].goto(u(i % 2 ? 'heavy' : 'index', `T${i}`), { waitUntil: 'load' }); tabs.push(pages[i]); }
    const bs = await br.newBrowserCDPSession();
    const ids = [];
    for (const p of tabs) { const s = await ctx.newCDPSession(p); const { targetInfo } = await s.send('Target.getTargetInfo'); ids.push(targetInfo.targetId); await s.detach(); }
    await bs.send('Target.activateTarget', { targetId: ids[9] }); await sleep(300);
    const sw = []; let cur = 9;
    for (let k = 0; k < 20; k++) {
      const nxt = (cur + 1 + (k % 3)) % 10; if (nxt === cur) continue;
      const p = tabs[nxt];
      const vis = p.evaluate(() => new Promise((r) => { if (document.visibilityState === 'visible') r(); else document.addEventListener('visibilitychange', () => r(), { once: true }); }));
      const t0 = performance.now();
      await bs.send('Target.activateTarget', { targetId: ids[nxt] }); await vis;
      sw.push(performance.now() - t0); cur = nxt; await sleep(150);
    }
    add(name, 'Tab switch latency (10 tabs)', fmt(median(sw)), `${sw.length} switches`, 'Median. CDP Target.activateTarget until target fires visibilitychange to visible (includes CDP round-trip + Playwright eval wake-up).');
    // 4. memory
    await sleep(2000);
    const tot = JSON.parse(PS('proctree.ps1', '-RootPid', String(child.pid)));
    add(name, 'Memory, 10 local pages open', fmt(tot.mb, 'MB'), '1 session', `Process-tree working set (${tot.procs} procs); about ${fmt((tot.mb - base0) / 10, 'MB')} per tab over the ${base0} MB one-tab baseline. 5 index + 5 heavy pages.`);
    await br.close().catch(() => {});
  } catch (e) { add(name, 'Session tasks (page load, tab switch, memory)', 'FAILED', '-', String(e).slice(0, 300)); }
  finally { try { execFileSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {} }
  add(name, 'Menu/overlay open latency', 'not measured', '-', 'Native browser menus are not drivable through CDP; no equivalent method.');
}

// ---- Flux ----
async function flux() {
  const exe = path.join(REPO, 'target', 'debug', 'flux.exe');
  if (!fs.existsSync(exe)) { add('Flux', 'all', 'FAILED', '-', `missing ${exe}; run: cargo build -p flux --bin flux`); return; }
  const ui = path.join(REPO, 'ui', 'dist');
  const benchVals = {}; const cs = [], idle = [];
  for (let i = 0; i < RUNS; i++) {
    const data = path.join(TMP, `flux-${i}`); fs.mkdirSync(data, { recursive: true });
    try {
      const r = JSON.parse(PS('coldstart.ps1', '-Exe', exe, '-EnvPairs', `FLUX_DATA_DIR=${data};FLUX_UI_DIR=${ui}`, '-HoldMs', '3000', '-TimeoutMs', '60000'));
      if (r.windowMs != null) cs.push(r.windowMs); if (r.idleMb != null) idle.push(r.idleMb); else console.log('flux run', i, JSON.stringify(r));
    } catch (e) { console.log('flux fail', String(e).slice(0, 200)); }
    const log = path.join(data, 'logs', 'flux.log');
    if (fs.existsSync(log)) for (const l of fs.readFileSync(log, 'utf8').split(/\r?\n/)) { const m = l.match(/bench:\s*(\w+)\s+([\d.]+)/); if (m) (benchVals[m[1]] ||= []).push(+m[2]); }
    await sleep(1000);
  }
  add('Flux', 'Cold start to visible window', cs.length ? fmt(median(cs)) : 'FAILED', `${cs.length}/${RUNS}`, 'Same method as Chrome/Brave. DEBUG build (target\\debug), so slower than a release build; temp FLUX_DATA_DIR, ui/dist.');
  add('Flux', 'Idle memory after start', fmt(median(idle), 'MB'), `${idle.length}/${RUNS}`, 'Process-tree working set 3 s after window appears; includes WebView2 msedgewebview2 children (descendants of flux.exe).');
  const b = (k, label, unit = 'ms') => add('Flux', label, benchVals[k] ? fmt(median(benchVals[k]), unit) : 'not available', benchVals[k] ? `${benchVals[k].length} samples` : '0', benchVals[k] ? `Median of \`bench: ${k}\` log lines in flux.log (app-internal timing, not externally comparable).` : `no \`bench: ${k}\` line in flux.log (instrumentation absent, or the action needs UI interaction that is not scripted).`);
  b('startup_chrome_ready', 'App-internal startup: chrome ready');
  b('tab_activate', 'Tab switch latency (internal, idle, agent control off)');
  b('overlay_open', 'Menu/overlay open latency (internal)');
  b('process_tree_mb', 'Memory (internal process_tree_mb)', 'MB');
  add('Flux', 'Page load / 10-page memory / scripted tab switch (agent control off)', 'not measured', '-', 'Agent control is off in these runs; see the agent control rows below.');
  await fluxAgent();
}

// ---- Flux with agent control on: automation API (127.0.0.1, per-run token read from <data>/automation.json) ----
async function fluxAgent() {
  const exe = path.join(REPO, 'target', 'debug', 'flux.exe');
  const NA = (task, why) => add('Flux (agent control)', task, 'not available', '-', why);
  if (!fs.existsSync(exe)) { NA('all Flux tasks', `missing ${exe}; run: cargo build -p flux`); return; }
  const data = path.join(TMP, 'flux-bench'); fs.mkdirSync(data, { recursive: true });
  const env = { ...process.env, FLUX_DATA_DIR: data, FLUX_UI_DIR: path.join(REPO, 'ui', 'dist'), FLUX_AUTOMATION: '1' };
  const child = spawn(exe, [], { env, stdio: 'ignore' });
  const logOf = () => { const f = path.join(data, 'logs', 'flux.log'); return fs.existsSync(f) ? fs.readFileSync(f, 'utf8') : ''; };
  const benchOf = (k) => [...logOf().matchAll(new RegExp(`bench:\\s*${k}\\s+([\\d.]+)`, 'g'))].map((m) => +m[1]);
  let sock, buf = '', waiters = [];
  const api = (o) => new Promise((res, rej) => { waiters.push(res); sock.write(JSON.stringify({ ...o, token: info.token }) + '\n'); setTimeout(() => rej(new Error('api timeout ' + o.cmd)), 40000); });
  let info;
  try {
    const f = path.join(data, 'automation.json');
    for (let i = 0; i < 300 && !fs.existsSync(f); i++) await sleep(100);
    if (!fs.existsSync(f)) throw new Error('automation.json never appeared');
    info = JSON.parse(fs.readFileSync(f, 'utf8'));
    const net = await import('node:net');
    sock = net.connect(info.port, '127.0.0.1');
    sock.on('data', (d) => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const l = buf.slice(0, i); buf = buf.slice(i + 1); const w = waiters.shift(); if (w) w(JSON.parse(l)); } });
    await sleep(2500); // let the chrome UI settle
    const base = `http://127.0.0.1:${PORT}/`;
    const evalNum = async (id, script) => { const r = await api({ cmd: 'eval', id, script }); return r.ok ? r.result : null; };
    // page load: new tab per run, poll Navigation Timing in the page
    for (const n of Object.keys(URLS)) {
      const v = [];
      for (let i = 0; i < RUNS; i++) {
        const r = await api({ cmd: 'new_tab', url: `${base}${URLS[n]}?r=D${n}${i}`, mode: 'shared' });
        const id = r.active_tab_id; let val = null;
        for (let k = 0; k < 100 && val == null; k++) { await sleep(100); const x = await evalNum(id, 'var t=performance.getEntriesByType("navigation")[0]; t && t.loadEventEnd>0 ? t.loadEventEnd-t.startTime : null'); if (typeof x === 'number') val = x; }
        if (val != null) v.push(val);
        await api({ cmd: 'close_tabs', ids: [id] }); await sleep(300);
      }
      add('Flux (agent control)', `Page load: ${n}`, v.length ? fmt(median(v)) : 'FAILED', `${v.length}/${RUNS}`, 'Median Navigation Timing loadEventEnd - startTime, read via automation eval; same site, no-store, shared session.');
    }
    // 10 tabs
    const base0 = JSON.parse(PS('proctree.ps1', '-RootPid', String(child.pid))).mb;
    const ids = [];
    for (let i = 0; i < 10; i++) { const r = await api({ cmd: 'new_tab', url: `${base}${URLS[i % 2 ? 'heavy' : 'index']}?r=T${i}`, mode: 'shared' }); ids.push(r.active_tab_id); await sleep(500); }
    await sleep(2500);
    const before = benchOf('tab_activate').length;
    const sw = []; let cur = 9;
    for (let k = 0; k < 20; k++) {
      const nxt = (cur + 1 + (k % 3)) % 10; if (nxt === cur) continue;
      const t0 = performance.now(); const r = await api({ cmd: 'activate_tab', id: ids[nxt] });
      if (r.ok) sw.push(performance.now() - t0); cur = nxt; await sleep(150);
    }
    add('Flux (agent control)', 'Tab switch latency (10 tabs), external round trip', sw.length ? fmt(median(sw)) : 'FAILED', `${sw.length} switches`, 'Median wall time of automation activate_tab request until reply (includes localhost TCP + event-loop hop; app reconciles the native show before replying). Not identical to Chrome CDP method.');
    const inn = benchOf('tab_activate').slice(before);
    add('Flux (agent control)', 'Tab switch latency (10 tabs), internal', inn.length ? fmt(median(inn)) : 'not available', `${inn.length} samples`, 'Median of `bench: tab_activate` log lines during the same switches.');
    await sleep(2000);
    const tot = JSON.parse(PS('proctree.ps1', '-RootPid', String(child.pid)));
    add('Flux (agent control)', 'Memory, 10 local pages open', fmt(tot.mb, 'MB'), '1 session', `Process-tree working set (${tot.procs} procs); about ${fmt((tot.mb - base0) / 10, 'MB')} per tab over the ${base0} MB start baseline. 5 index + 5 heavy. Debug build, agent control on; same proctree.ps1 method as Chrome/Brave.`);
    // overlay: ask the chrome to open an overlay (UI answers with overlay_commit)
    const ob = benchOf('overlay_open').length;
    for (let i = 0; i < 5; i++) { await api({ cmd: 'overlay', open: true }); await sleep(800); await api({ cmd: 'overlay', open: false }); await sleep(500); }
    const ov = benchOf('overlay_open').slice(ob);
    add('Flux (agent control)', 'Menu/overlay open latency (internal)', ov.length ? fmt(median(ov)) : 'not available', `${ov.length} samples`, ov.length ? 'Median of `bench: overlay_open` after automation `overlay` command (snapshot + commit path).' : 'automation `overlay` did not produce a `bench: overlay_open` line (UI did not commit, or the page snapshot path was not taken).');
  } catch (e) { NA('agent control tasks', String(e).slice(0, 300)); }
  finally { try { sock?.destroy(); } catch {} try { execFileSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' }); } catch {} }
}

try {
  const exes = { chrome: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', brave: 'C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe' };
  for (const n of ['chrome', 'brave']) if (ONLY.includes(n)) await chromiumBench(n === 'chrome' ? 'Chrome' : 'Brave', exes[n]);
  if (ONLY.includes('flux')) await flux();
} finally { server.close(); }

const md = ['# Benchmark results', '', `Run: ${new Date().toISOString()} on ${os.type()} ${os.release()}, ${os.cpus()[0].model}, ${Math.round(os.totalmem() / 2 ** 30)} GB RAM. Temp profiles: ${TMP}`, '', '| Browser | Task | Value | Runs | Notes |', '|---|---|---|---|---|', ...rows.map((r) => `| ${r.browser} | ${r.task} | ${r.value} | ${r.runs} | ${r.notes.replace(/\|/g, '/')} |`), ''].join('\n');
fs.writeFileSync(path.join(HERE, 'RESULTS.md'), md);
console.log('wrote bench/RESULTS.md');
process.exit(0);
