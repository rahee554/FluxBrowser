<script lang="ts">
  import { SHADERS, VERT } from "./live";
  import { look } from "./edition";
  // A moving background, drawn by the graphics card at a reduced size and 30 pictures a second. It follows the pointer,
  // and stands still while Flux is not in front, or when Windows is set to show no animations.
  let { name }: { name: string } = $props();
  const calm = $derived(look().motion === "less"); // the animations switch in Settings
  const still = matchMedia("(prefers-reduced-motion: reduce)");

  function draw(c: HTMLCanvasElement) {
    const shader = SHADERS[name];
    const gl = c.getContext("webgl", { alpha: false, antialias: false, depth: false, powerPreference: "low-power" });
    if (!gl || !shader) return;
    const part = (type: number, src: string) => { const s = gl.createShader(type)!; gl.shaderSource(s, src); gl.compileShader(s); return s; };
    const p = gl.createProgram()!;
    gl.attachShader(p, part(gl.VERTEX_SHADER, VERT)); gl.attachShader(p, part(gl.FRAGMENT_SHADER, shader.code));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return console.error("wallpaper", name, gl.getProgramInfoLog(p));
    gl.useProgram(p);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0); gl.bindAttribLocation(p, 0, "p"); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    const at = (n: string) => gl.getUniformLocation(p, n), uT = at("t"), uR = at("r"), uM = at("m"), uK = at("k");
    let to = [0.5, 0.5], m = [0.5, 0.5], near = 0, k = 0, time = 40, last = 0, raf = 0, idle: ReturnType<typeof setTimeout> | undefined;
    const size = () => {
      const s = Math.min(1, shader.scale * devicePixelRatio), w = Math.max(1, Math.round(c.clientWidth * s)), h = Math.max(1, Math.round(c.clientHeight * s));
      if (c.width !== w || c.height !== h) { c.width = w; c.height = h; gl.viewport(0, 0, w, h); }
    };
    const paint = () => { size(); gl.uniform1f(uT, time); gl.uniform2f(uR, c.width, c.height); gl.uniform2f(uM, m[0], m[1]); gl.uniform1f(uK, k); gl.drawArrays(gl.TRIANGLES, 0, 3); };
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      const d = now - last;
      if (d < 31) return;
      last = now;
      const s = Math.min(d, 100) / 1000, ease = 1 - Math.exp(-s * 4);
      time += s; m = m.map((v, i) => v + (to[i] - v) * ease); k += (near - k) * ease;
      paint();
    };
    const run = () => { cancelAnimationFrame(raf); if (!document.hidden && document.hasFocus() && !still.matches && !calm) { last = performance.now(); raf = requestAnimationFrame(frame); } else paint(); };
    // Focus moves between the page and the bars: only its end counts.
    const soon = () => { clearTimeout(idle); idle = setTimeout(run, 150); };
    const move = (e: PointerEvent) => { const r = c.getBoundingClientRect(); to = [(e.clientX - r.left) / r.width, 1 - (e.clientY - r.top) / r.height]; near = to.every((v) => v >= 0 && v <= 1) ? 1 : 0; };
    const out = () => (near = 0);
    const ro = new ResizeObserver(paint);
    ro.observe(c);
    window.addEventListener("pointermove", move, { passive: true }); document.addEventListener("pointerleave", out);
    window.addEventListener("focus", soon); window.addEventListener("blur", soon); document.addEventListener("visibilitychange", soon); still.addEventListener("change", run);
    run();
    return () => {
      cancelAnimationFrame(raf); clearTimeout(idle); ro.disconnect();
      window.removeEventListener("pointermove", move); document.removeEventListener("pointerleave", out);
      window.removeEventListener("focus", soon); window.removeEventListener("blur", soon); document.removeEventListener("visibilitychange", soon); still.removeEventListener("change", run);
      gl.getExtension("WEBGL_lose_context")?.loseContext();
    };
  }
</script>

{#key name}<canvas aria-hidden="true" {@attach (c) => draw(c as HTMLCanvasElement)}></canvas>{/key}

<style>
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; animation: fade 500ms var(--ease-out); }
</style>
