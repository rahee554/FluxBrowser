<script lang="ts">
  import { untrack } from "svelte";
  import { ui } from "./ui.svelte";
  import { app, colourName, PALETTE } from "./store.svelte";
  import { cutout, modal, radios, send } from "./ipc.svelte";
  import { feat, Acct } from "./edition";
  import { proxyError, UA_PRESETS, uaPresetOf } from "./netopts";

  let name = $state(""), color = $state(PALETTE[0]), ua = $state(""), preset = $state("default"), proxy = $state(""), shields = $state<"default" | "on" | "off">("default");
  const x = $derived(app.s.sessions.find((s) => s.id === ui.sessionEdit));
  // Load form once per open (untrack: state pushes must not reset edits).
  $effect(() => {
    const id = ui.sessionEdit;
    if (!id) return;
    untrack(() => {
      const s = app.s.sessions.find((v) => v.id === id);
      if (!s) { ui.sessionEdit = null; return; }
      name = s.name; color = s.color ?? PALETTE[0]; ua = s.user_agent ?? ""; preset = uaPresetOf(ua); proxy = s.proxy ?? ""; shields = s.shields == null ? "default" : s.shields ? "on" : "off";
    });
  });
  const err = $derived(proxyError(proxy));
  const close = () => (ui.sessionEdit = null);
  function pick(id: string) { preset = id; if (id !== "custom") ua = UA_PRESETS.find((p) => p.id === id)!.ua; }
  function save() {
    if (!x || err || !name.trim()) return;
    send({ cmd: "update_session", id: x.id, name: name.trim(), color, ...(feat("per_tab_ua") ? { user_agent: ua.trim() || null } : {}), ...(feat("isolated_accounts") ? { proxy: proxy.trim() || null } : {}) });
    const want = shields === "default" ? null : shields === "on";
    if (want !== (x.shields ?? null)) send({ cmd: "shield_session", session_id: x.id, enabled: want });
    close();
  }
  function key(e: KeyboardEvent) {
    if (e.key === "Escape") close();
    else if (e.key === "Enter" && e.target instanceof HTMLInputElement) save();
  }
</script>

{#if ui.sessionEdit && x}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onpointerdown={(e) => e.target === e.currentTarget && close()}>
    <div class="dlg popup" use:cutout use:modal={"input"} role="dialog" tabindex="-1" aria-modal="true" aria-label="{Acct} settings" onkeydown={key}>
      <h2>{Acct} settings</h2>
      <label>Name<input class="field" bind:value={name} /></label>
      <div class="sw" role="radiogroup" aria-label="Colour" use:radios>
        {#each PALETTE as c}
          <button class="s" class:sel={c === color} style:background={c} role="radio" aria-checked={c === color} aria-label={colourName(c)} title={colourName(c)} onclick={() => (color = c)}></button>
        {/each}
      </div>
      {#if feat("per_tab_ua")}<label>User agent
        <select class="field" value={preset} onchange={(e) => pick(e.currentTarget.value)}>
          {#each UA_PRESETS as p}<option value={p.id}>{p.label}</option>{/each}
        </select>
      </label>
      {#if preset !== "default"}
        <input class="field mono" aria-label="User-Agent string" bind:value={ua} oninput={() => (preset = uaPresetOf(ua.trim()))} placeholder="Mozilla/5.0 ..." />
      {/if}{/if}
      <div class="lbl">Shields
        <div class="seg" role="radiogroup" aria-label="Shields override" use:radios>
          {#each [["default", "Follow global"], ["on", "Always on"], ["off", "Always off"]] as [v, l]}
            <button role="radio" aria-checked={shields === v} class:on={shields === v} onclick={() => (shields = v as typeof shields)}>{l}</button>
          {/each}
        </div>
      </div>
      {#if feat("isolated_accounts")}<label>Proxy
        <input class="field mono" bind:value={proxy} placeholder="http://host:port or socks5://host:port" aria-invalid={!!err} aria-describedby="px-err" />
      </label>
      {#if err}<p id="px-err" class="bad" role="alert">{err}</p>{/if}
      <p class="muted note">Changing the proxy reloads this session's tabs. It keeps separate sign-ins per proxy, so you may need to sign in again.</p>{/if}
      <div class="acts">
        <button class="btn" onclick={close}>Cancel</button>
        <button class="btn primary" disabled={!!err || !name.trim()} onclick={save}>Save</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { z-index: 100; padding-top: 10vh; }
  .dlg { width: min(440px, calc(100vw - 32px)); padding: 16px; display: grid; gap: 10px; }
  h2 { margin: 0; font-size: 14px; font-weight: 600; }
  label { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .mono { font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
  .note, .bad { margin: 0; font-size: 12px; line-height: 1.4; }
  .bad { color: var(--danger); }
  .acts { display: flex; justify-content: flex-end; gap: 8px; }
  .lbl { display: grid; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .seg { display: flex; padding: 2px; gap: 2px; border-radius: var(--radius-sm); background: var(--surface-2); }
  .seg button { flex: 1; height: 26px; border-radius: 4px; font-size: 12px; color: var(--text-muted); }
  .seg button.on { background: var(--raised); color: var(--text); box-shadow: 0 0 0 1px var(--border); }
  .sw { display: flex; gap: 8px; }
  .s { width: 24px; height: 24px; border-radius: 50%; border: 2px solid transparent; background-clip: padding-box; }
  .s.sel { box-shadow: 0 0 0 2px var(--raised), 0 0 0 4px var(--text); }
</style>
