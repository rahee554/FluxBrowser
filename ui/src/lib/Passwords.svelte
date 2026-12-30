<script lang="ts">
  import { onMount } from "svelte";
  import { app, hostOf } from "./store.svelte";
  import { confirmDialog, menuAt, toast } from "./ui.svelte";
  import { copyText, send } from "./ipc.svelte";
  import { hidePassword, logins, prove, scopes } from "./logins.svelte";
  import type { Login } from "./types";
  import Icon from "./Icon.svelte";
  import SiteLetter from "./SiteLetter.svelte";

  onMount(() => { send({ cmd: "logins_list" }); return hidePassword; });
  let q = $state("");
  const on = $derived(app.s.settings.privacy?.password_manager ?? true);
  const places = $derived(scopes());
  // A profile that was locked meanwhile must not leave its entries here.
  const all = $derived((logins.items ?? []).filter((x) => places.some((p) => p.id === x.scope)));
  const hit = (x: Login) => { const n = q.trim().toLowerCase(); return !n || `${x.origin} ${x.username}`.toLowerCase().includes(n); };
  const saved = $derived(all.filter((x) => !x.never));
  const list = $derived(saved.filter(hit).sort((a, b) => hostOf(a.origin).replace(/^www\./, "").localeCompare(hostOf(b.origin).replace(/^www\./, "")) || a.username.localeCompare(b.username)));
  const never = $derived(all.filter((x) => x.never));
  const PAGE = 60;
  let room = $state(PAGE);
  const place = (x: Login) => (x.scope ? places.find((p) => p.id === x.scope)?.name : "");
  const copyName = (x: Login) => (copyText(x.username) ? toast("Username copied", "info", undefined, { icon: "copy" }) : toast("Could not copy", "error"));
  const forget = (x: Login) => confirmDialog({ title: "Delete this password?", danger: true, confirm: "Delete", message: `${hostOf(x.origin)}${x.username ? `, ${x.username}` : ""}\nThe account on the site stays as it is.`, onOk: () => send({ cmd: "login_delete", scope: x.scope, login_id: x.id }) });
  // Import and export belong to one profile: ask which when there are several.
  const forPlace = (e: MouseEvent, run: (scope: string) => void) => (places.length > 1 ? menuAt(e.currentTarget as Element, places.map((p) => ({ label: p.name, run: () => run(p.id) }))) : run(""));
</script>

<section data-k="password login sign in autofill username manager"><h2>Saving</h2>
  <div class="set"><span class="tx"><span>Save and fill in passwords</span><span class="note">Flux asks after you sign in, and offers the saved names when you click into a login field. They are encrypted on this computer.</span></span>
    <button class="swt" role="switch" aria-checked={on} aria-label="Save and fill in passwords" onclick={() => send({ cmd: "set_settings", settings: { privacy: { password_manager: !on } } })}><i></i></button></div>
  <div class="set"><span class="tx"><span>Bring them from another browser</span><span class="note">Export a CSV file there, choose it here, then delete the file: anyone can read it.</span></span>
    <button class="btn" onclick={(e) => forPlace(e, (scope) => send({ cmd: "logins_import", scope }))}>Import…</button><button class="btn" disabled={!saved.length} onclick={(e) => forPlace(e, (scope) => prove({ cmd: "logins_export", scope }))}>Export…</button></div>
</section>

<section data-k="password saved list show copy"><h2>Saved{#if saved.length}<span class="n">{saved.length}</span>{/if}<button class="btn add" onclick={() => (logins.edit = {})}><Icon name="plus" size={14} />Add</button></h2>
  {#if saved.length > 6}<div class="set find"><Icon name="search" size={15} /><input class="bare" bind:value={q} oninput={() => (room = PAGE)} placeholder="Search sites and names" aria-label="Search saved passwords" spellcheck="false" /></div>{/if}
  {#if logins.error}<div class="set"><Icon name="warn" size={16} /><span class="tx"><span>{logins.error}</span></span></div>
  {:else if logins.items && !list.length}<div class="set none"><span class="tx"><span class="note">{saved.length ? "Nothing has that name." : "Nothing is saved yet. Sign in to a site and Flux asks."}</span></span></div>{/if}
  {#each list.slice(0, room) as x (x.scope + x.id)}
    {@const shown = logins.shown?.id === x.id ? logins.shown.password : null}
    <div class="set row"><SiteLetter name={x.origin} />
      <span class="tx"><span class="truncate" title={x.origin}>{hostOf(x.origin).replace(/^www\./, "")}{#if place(x)}<span class="chip-s">{place(x)}</span>{/if}</span><span class="note truncate">{x.username || "No username"}</span></span>
      <code class="pw" class:open={shown !== null}>{shown ?? "••••••••"}</code>
      <button class="icon-btn" aria-label={shown === null ? `Show the password for ${hostOf(x.origin)}` : "Hide the password"} title={shown === null ? "Show" : "Hide"} onclick={() => (shown === null ? prove({ cmd: "login_reveal", scope: x.scope, login_id: x.id }) : hidePassword())}><Icon name={shown === null ? "eye" : "eyeoff"} size={16} /></button>
      <button class="icon-btn" aria-label="Copy the password for {hostOf(x.origin)}" title="Copy password" onclick={() => prove({ cmd: "login_copy", scope: x.scope, login_id: x.id })}><Icon name="copy" size={16} /></button>
      <button class="icon-btn" aria-label="More for {hostOf(x.origin)}" title="More" onclick={(e) => menuAt(e.currentTarget, [{ label: "Copy username", icon: "copy", disabled: !x.username, run: () => copyName(x) }, { label: "Edit…", icon: "edit", run: () => (logins.edit = { login: x }) }, { sep: true }, { label: "Delete…", icon: "trash", danger: true, run: () => forget(x) }])}><Icon name="more" size={16} /></button></div>
  {/each}
  {#if list.length > room}<div class="set"><button class="btn quiet" onclick={() => (room += 200)}>Show {Math.min(200, list.length - room)} more</button></div>{/if}
</section>

{#if never.length}
  <section data-k="password never ask"><h2>Never ask here</h2>
    {#each never as x (x.scope + x.id)}<div class="set row"><SiteLetter name={x.origin} /><span class="tx"><span class="truncate">{hostOf(x.origin)}</span></span><button class="btn" aria-label="Ask again for {hostOf(x.origin)}" onclick={() => send({ cmd: "login_delete", scope: x.scope, login_id: x.id })}>Ask again</button></div>{/each}
  </section>
{/if}

<style>
  section { margin-bottom: 24px; } h2 { display: flex; align-items: center; gap: 8px; min-height: 28px; margin: 0 0 8px; font-size: 13px; font-weight: 600; }
  .n { font-weight: 500; color: var(--text-muted); font-variant-numeric: tabular-nums; } .add { margin-left: auto; display: flex; align-items: center; gap: 5px; font-weight: 500; }
  .set { display: flex; align-items: center; gap: 12px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-bottom-width: 0; }
  h2 + .set { border-radius: var(--radius) var(--radius) 0 0; }
  .set:last-child { border-bottom-width: 1px; border-bottom-left-radius: var(--radius); border-bottom-right-radius: var(--radius); }
  .row { gap: 6px; padding-right: 10px; } .row .tx { margin-left: 6px; }
  .find { min-height: 40px; padding: 0 16px; color: var(--text-muted); } .bare { flex: 1; height: 38px; border: 0; background: none; color: var(--text); outline: none; }
  .none { justify-content: center; text-align: center; }
  .tx { flex: 1; min-width: 0; display: grid; gap: 2px; } .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  .chip-s { margin-left: 8px; padding: 1px 7px; border-radius: 8px; font-size: 11px; color: var(--text-muted); background: var(--surface-2); }
  .pw { max-width: 220px; overflow-wrap: anywhere; font-size: 12px; color: var(--text-faint); } .pw.open { color: var(--text); user-select: text; font-size: 13px; }
</style>
