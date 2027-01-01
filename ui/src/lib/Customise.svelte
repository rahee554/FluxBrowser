<script lang="ts">
  import { app } from "./store.svelte";
  import { radios, send } from "./ipc.svelte";
  import { background, COLOURS, GRADIENTS, LIVE, WALLPAPERS } from "./background";
  import { ACCENTS } from "./theme";
  import type { NewTabSettings } from "./types";
  import Icon from "./Icon.svelte";

  // Look of the new tab page and the accent colour. Used by the panel on that page and by Settings, Appearance.
  let { panel = false }: { panel?: boolean } = $props();
  const s = $derived(app.s.settings), n = $derived(s.new_tab);
  const cur = $derived(s.page_background ?? "theme");
  const setBg = (v: string) => send({ cmd: "set_settings", settings: { page_background: v } });
  const own = $derived(/^grad:(#[0-9a-f]{6}),(#[0-9a-f]{6})$/i.exec(cur));
  let over = $state(""); // a live wallpaper moves in its own tile while the pointer is on it
  let a = $state("#5b8def"), b = $state("#8b6cf0");
  $effect(() => { if (own) { a = own[1]; b = own[2]; } });
  const picture = $derived(cur === "image" || (app.s.background_rev ?? 0) > 0);
  import { hereColour } from "./profiles.svelte";
  const accent = $derived(s.accent ?? "default");
  const customAccent = $derived(!ACCENTS.some(([v]) => v === accent));
  const SHOW: [keyof NewTabSettings, string][] = [["search", "Search box"], ["clock", "Clock and date"], ["bookmarks", "Bookmarks"], ["visited", "Most visited sites"], ["recent", "Recently closed tabs"]];
</script>

{#snippet sw(v: string, label: string)}
  <button class="t" role="radio" aria-checked={cur === v} aria-label={label} title={label} style:background={background(v, app.s.background_rev)?.css ?? "var(--bg)"} onclick={() => setBg(v)} onpointerenter={() => (over = v)} onpointerleave={() => (over = "")}>{#if over === v && v.startsWith("live:")}{#await import("./LiveWallpaper.svelte") then { default: Live }}<Live name={v.slice(5)} />{/await}{/if}{#if cur === v}<span class="ck"><Icon name="check" size={14} /></span>{/if}</button>
{/snippet}

<div class="cz" class:panel>
  <h3>Wallpaper</h3>
  <div class="grid" role="radiogroup" aria-label="Wallpaper" use:radios>
    {#each WALLPAPERS as [v, l]}{@render sw(`wall:${v}`, l)}{/each}
  </div>
  <h3>Live wallpaper</h3>
  <div class="grid" role="radiogroup" aria-label="Live wallpaper" use:radios>
    {#each LIVE as [v, l]}{@render sw(`live:${v}`, l)}{/each}
  </div>
  <p class="muted">They move slowly and follow the pointer. They rest while Flux is not in front.</p>
  <h3>Your picture</h3>
  <div class="row">
    {#if picture}<span class="mine">{@render sw("image", "Your picture")}</span>{/if}
    <button class="btn" onclick={() => send({ cmd: "pick_background" })}><Icon name="upload" size={14} />{picture ? "Change your picture…" : "Use your own picture…"}</button>
  </div>
  {#if cur === "image" && n}<label class="row dim">Darken the picture<input type="range" min="0" max="80" step="5" value={n.dim} onchange={(e) => send({ cmd: "set_settings", settings: { new_tab: { dim: +e.currentTarget.value } } })} /></label>{/if}

  <h3>Colour</h3>
  <div class="grid sm" role="radiogroup" aria-label="Colour" use:radios>
    {@render sw("theme", "Plain")}{#each GRADIENTS as [v, l]}{@render sw(`grad:${v}`, l)}{/each}{#each COLOURS as c}{@render sw(c, c)}{/each}
  </div>
  <div class="row mix">
    <input type="color" aria-label="First colour" bind:value={a} onchange={() => setBg(`grad:${a},${b}`)} /><input type="color" aria-label="Second colour" bind:value={b} onchange={() => setBg(`grad:${a},${b}`)} />
    <span class="pv" style:background="linear-gradient(150deg, {a}, {b})"></span>
    <button class="btn" title="Use both colours" onclick={() => setBg(`grad:${a},${b}`)}>Gradient</button><button class="btn" title="Use the first colour only" onclick={() => setBg(a)}>Solid</button>
  </div>

  <h3>Accent</h3>
  <div class="acc" role="radiogroup" aria-label="Accent colour" use:radios>
    {#each ACCENTS as [v, l]}<button role="radio" aria-checked={accent === v} aria-label={l} title={l} class:own={v === "default"} style:background={v === "default" ? hereColour() : v} onclick={() => send({ cmd: "set_settings", settings: { accent: v } })}>{#if v === "default"}<Icon name="user" size={14} />{/if}</button>{/each}
    <label class="any" class:on={customAccent} title="Any colour"><input type="color" aria-label="Any accent colour" value={customAccent ? accent : hereColour()} onchange={(e) => send({ cmd: "set_settings", settings: { accent: e.currentTarget.value } })} /></label>
  </div>

  {#if n}
    <h3>Show on the new tab page</h3>
    {#each SHOW as [k, l]}<div class="row show"><span>{l}</span><button class="swt" role="switch" aria-checked={!!n[k]} aria-label={l} onclick={() => send({ cmd: "set_settings", settings: { new_tab: { [k]: !n[k] } } })}><i></i></button></div>{/each}
  {/if}
</div>

<style>
  .cz { display: grid; gap: 8px; }
  h3 { margin: 12px 0 2px; font-size: 12.5px; font-weight: 600; } h3:first-child { margin-top: 0; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(92px, 1fr)); gap: 10px; }
  .grid.sm { grid-template-columns: repeat(auto-fill, minmax(34px, 1fr)); gap: 8px; }
  .t { position: relative; aspect-ratio: 16 / 10; width: 100%; border-radius: 10px; border: 1px solid var(--border-strong); overflow: hidden; }
  .sm .t { aspect-ratio: 1; border-radius: 10px; }
  .t:hover { border-color: var(--text-muted); }
  .t[aria-checked="true"] { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--accent); }
  .t:focus-visible { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--text); }
  .ck { position: absolute; right: 5px; bottom: 5px; width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; background: var(--accent); color: var(--on-accent); }
  .sm .ck { right: 50%; bottom: 50%; transform: translate(50%, 50%); }
  p { margin: 0; font-size: 12px; line-height: 1.4; }
  .row { display: flex; align-items: center; gap: 8px; min-height: 32px; }
  .row .btn { display: inline-flex; align-items: center; gap: 6px; }
  .mine { width: 74px; }
  .dim input { flex: 1; }
  .pv { width: 40px; height: 28px; border-radius: var(--radius-sm); border: 1px solid var(--border-strong); }
  .mix { margin-top: 4px; }
  .mix input { width: 32px; height: 28px; padding: 0; overflow: hidden; border-radius: var(--radius-sm); border: 1px solid var(--border-input); background: none; }
  input::-webkit-color-swatch-wrapper { padding: 0; } input::-webkit-color-swatch { border: 0; border-radius: 0; }
  .show { justify-content: space-between; }
  .acc { display: flex; flex-wrap: wrap; gap: 8px; padding: 4px 2px; }
  .acc button, .any { width: 24px; height: 24px; border-radius: 50%; border: 1px solid #0000002e; }
  .acc button[aria-checked="true"], .any.on { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--accent); }
  .acc button:focus-visible, .any:focus-within { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--text); }
  /* The one that changes with the profile has a figure in it. */
  .acc .own { display: grid; place-items: center; color: #fff; }
  .any { overflow: hidden; background: conic-gradient(#e5654f, #e8a23a, #5bb26a, #2fa8a0, #5b8def, #8b6cf0, #e0699a, #e5654f); }
  .any input { width: 100%; height: 100%; opacity: 0; }
  .panel .grid:not(.sm) { grid-template-columns: repeat(3, 1fr); }
</style>
