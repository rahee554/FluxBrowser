<script lang="ts">
  import { untrack } from "svelte";
  // "Signal run": a spark runs between two lines and changes sides to pass the breaks in the line. For the time without internet.
  // Space, the up and down arrows, or a click. Nothing is drawn or counted unless a round runs.
  let { playing = $bindable(false) }: { playing?: boolean } = $props();
  const W = 640, H = 190, TOP = 34, FLOOR = 156, X = 110, R = 9, FLIP = 0.2; // seconds from side to side
  const ls = (v?: number) => { try { if (v != null) localStorage.setItem("dl.game.best", String(v)); return Number(localStorage.getItem("dl.game.best")) || 0; } catch { return v ?? 0; } };
  let phase = $state<"ready" | "run" | "over">("ready"), score = $state(0), best = $state(ls()), record = $state(false);
  let btn: HTMLButtonElement | undefined = $state(), cv: HTMLCanvasElement | undefined = $state();
  $effect(() => { playing = phase === "run"; });

  interface Block { x: number; w: number; h: number; up: boolean; done?: boolean }
  interface Dot { x: number; y: number }
  let blocks: Block[] = [], dots: Dot[] = [], trail: number[] = [], bits: { x: number; y: number; vx: number; vy: number; a: number }[] = [];
  let y = FLOOR - R, up = false, dist = 0, bonus = 0, next = 0, raf = 0, last = 0, ended = 0;
  const speed = () => Math.min(640, 270 + dist / 45);

  function start() {
    blocks = []; dots = []; trail = []; bits = []; y = FLOOR - R; up = false; dist = 0; bonus = 0; next = W + 60; score = 0; record = false;
    phase = "run"; last = performance.now(); cancelAnimationFrame(raf); raf = requestAnimationFrame(frame);
  }
  function press() {
    if (phase === "run") up = !up;
    else if (performance.now() - ended > 350) start(); // a late press must not skip the result
  }
  /** One break at a time, and always enough room to change sides before the next one. */
  function more() {
    while (next < W + 200) {
      const v = speed(), w = 26 + Math.random() * 46, side = Math.random() < 0.5;
      blocks.push({ x: next, w, h: 26 + Math.random() * 26, up: side });
      if (Math.random() < 0.55) for (let i = 0; i < 3; i++) dots.push({ x: next + w / 2 + (i - 1) * 24, y: side ? FLOOR - 22 : TOP + 22 });
      next += w + v * (FLIP + 0.24 + Math.random() * 0.6);
    }
  }
  function step(d: number) {
    const dx = speed() * d, to = up ? TOP + R : FLOOR - R, was = Math.floor(dist / 10);
    dist += dx; next -= dx;
    for (const b of blocks) b.x -= dx;
    for (const c of dots) c.x -= dx;
    y += Math.sign(to - y) * Math.min(Math.abs(to - y), ((FLOOR - TOP - 2 * R) / FLIP) * d);
    trail.unshift(y); if (trail.length > 16) trail.pop();
    blocks = blocks.filter((b) => b.x + b.w > -20);
    dots = dots.filter((c) => { if (Math.hypot(c.x - X, c.y - y) < R + 9) { bonus += 25; burst(c.x, c.y, 5); return false; } return c.x > -20; });
    more();
    if (Math.floor(dist / 10) !== was) score = Math.floor(dist / 10) + bonus;
    // A little forgiving: the spark is hit with its core.
    if (blocks.some((b) => X + R - 4 > b.x && X - R + 4 < b.x + b.w && (b.up ? y - R + 4 < TOP + b.h : y + R - 4 > FLOOR - b.h))) end();
  }
  function burst(x: number, at: number, n: number) { for (let i = 0; i < n; i++) { const a = Math.random() * 6.3, v = 40 + Math.random() * 160; bits.push({ x, y: at, vx: Math.cos(a) * v, vy: Math.sin(a) * v, a: 1 }); } }
  function end() { burst(X, y, 26); ended = performance.now(); score = Math.floor(dist / 10) + bonus; record = score > best; if (record) best = ls(score); phase = "over"; }
  function frame(now: number) {
    const d = Math.min(now - last, 50) / 1000; last = now;
    if (phase === "run") { step(d / 2); if (phase === "run") step(d / 2); }
    for (const b of bits) { b.x += b.vx * d; b.y += b.vy * d; b.a -= d * 1.7; }
    bits = bits.filter((b) => b.a > 0);
    draw();
    if (phase === "run" || bits.length) raf = requestAnimationFrame(frame);
  }
  function draw() {
    const g = cv?.getContext("2d"); if (!cv || !g) return;
    const s = Math.max(1, (cv.clientWidth * devicePixelRatio) / W), css = getComputedStyle(cv);
    if (cv.width !== Math.round(W * s)) { cv.width = Math.round(W * s); cv.height = Math.round(H * s); }
    g.setTransform(s, 0, 0, s, 0, 0); g.clearRect(0, 0, W, H);
    const lane = g.createLinearGradient(0, 0, W, 0); lane.addColorStop(0, "#8b5cff"); lane.addColorStop(0.5, "#4f7bff"); lane.addColorStop(1, "#1fc8ff");
    g.lineCap = "round"; g.lineWidth = 4; g.strokeStyle = lane;
    for (const top of [true, false]) {
      // The line stops at a break.
      let x = 0; const at = top ? TOP - 2 : FLOOR + 2;
      for (const b of blocks.filter((b) => b.up === top)) { if (b.x - 8 > x) line(g, x, b.x - 8, at); x = Math.max(x, b.x + b.w + 8); }
      if (x < W) line(g, x, W, at);
    }
    for (const b of blocks) {
      g.fillStyle = css.getPropertyValue("--danger-now") || "#e5654f";
      g.beginPath(); g.roundRect(b.x, b.up ? TOP - 6 : FLOOR - b.h + 6, b.w, b.h, 7); g.fill();
    }
    g.fillStyle = "#e8a23a"; for (const c of dots) { g.beginPath(); g.arc(c.x, c.y, 5, 0, 7); g.fill(); }
    trail.forEach((t, i) => { g.globalAlpha = 0.34 * (1 - i / 16); g.fillStyle = "#4f7bff"; g.beginPath(); g.arc(X - i * 6, t, R * (1 - i / 22), 0, 7); g.fill(); });
    g.globalAlpha = 1;
    for (const b of bits) { g.globalAlpha = Math.max(0, b.a); g.fillStyle = "#1fc8ff"; g.beginPath(); g.arc(b.x, b.y, 2.6, 0, 7); g.fill(); }
    g.globalAlpha = 1;
    if (phase !== "over") { g.fillStyle = "#4f7bff"; g.beginPath(); g.arc(X, y, R, 0, 7); g.fill(); g.fillStyle = "#fff"; g.beginPath(); g.arc(X, y, R * 0.52, 0, 7); g.fill(); }
  }
  function line(g: CanvasRenderingContext2D, a: number, b: number, y: number) { g.beginPath(); g.moveTo(a, y); g.lineTo(b, y); g.stroke(); }
  $effect(() => {
    if (!cv) return;
    blocks = [{ x: 300, w: 50, h: 44, up: false }, { x: 470, w: 40, h: 40, up: true }]; dots = [{ x: 301, y: 56 }, { x: 325, y: 56 }, { x: 349, y: 56 }];
    untrack(draw); // a new phase must not start this again
    const ro = new ResizeObserver(draw); ro.observe(cv);
    return () => { ro.disconnect(); cancelAnimationFrame(raf); };
  });
  function key(e: KeyboardEvent) {
    if (![" ", "ArrowUp", "ArrowDown"].includes(e.key) || e.ctrlKey || e.altKey || e.metaKey) return;
    const el = e.target as Element;
    if (el !== btn && el.closest?.("input, textarea, select, button, a, [role=menu], [role=tab]")) return;
    if (e.key !== " " && phase !== "run") return;
    e.preventDefault();
    if (!e.repeat) press();
  }
  const pause = () => { if (phase === "run") { ended = 0; phase = "ready"; cancelAnimationFrame(raf); } };
</script>

<svelte:window onkeydown={key} onblur={pause} />

<button class="game" bind:this={btn} onpointerdown={(e) => { if (e.button === 0) press(); }} onclick={(e) => { if (e.detail === 0 && phase !== "run") press(); }} aria-label="Signal run, a small game. Press space to change sides.">
  <canvas bind:this={cv} style:aspect-ratio="{W} / {H}"></canvas>
  {#if phase !== "run"}<span class="msg">{#if phase === "over"}<b>{record ? "New best" : "Signal lost"}: {score}</b>{/if}<span>Press <kbd>Space</kbd> or click to {phase === "over" ? "try again" : "play"}</span></span>{/if}
  <span class="sc">{#if best}<span>Best {best}</span>{/if}<b>{score}</b></span>
</button>

<style>
  .game { position: relative; display: block; width: min(640px, 100%); flex: none; border-radius: var(--radius); background: var(--surface); border: 1px solid var(--border); overflow: hidden; touch-action: none; user-select: none; }
  canvas { display: block; width: 100%; --danger-now: #e5654f; }
  .msg { position: absolute; inset: 0; display: grid; align-content: center; justify-items: center; gap: 8px; font-size: 13px; background: color-mix(in srgb, var(--bg) 62%, transparent); animation: fade 160ms var(--ease-out); }
  .msg b { font-size: 18px; }
  kbd { padding: 2px 8px; border: 1px solid var(--border-strong); border-radius: var(--radius-sm); font: 600 12px var(--font); background: var(--surface-2); }
  .sc { position: absolute; right: 14px; top: 8px; display: flex; gap: 14px; font-size: 13px; font-variant-numeric: tabular-nums; } .sc span { color: var(--text-muted); }
</style>
