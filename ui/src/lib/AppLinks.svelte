<script lang="ts">
  import { app } from "./store.svelte";
  import { send } from "./ipc.svelte";

  // Where e-mail and phone links go. `{url}` is replaced with the link (app.rs `blocked`).
  const uid = $props.id();
  const SITES: [string, string][] = [
    ["https://mail.google.com/mail/?extsrc=mailto&url={url}", "Gmail"],
    ["https://outlook.live.com/mail/deeplink/compose?to={url}", "Outlook.com"],
    ["https://outlook.office.com/mail/deeplink/compose?to={url}", "Outlook for work or school"],
    ["https://compose.mail.yahoo.com/?To={url}", "Yahoo Mail"],
  ];
  const mail = $derived(app.s.settings.mail_links ?? "ask"), phone = $derived(app.s.settings.phone_links ?? "ask");
  const known = $derived(mail === "ask" || mail === "off" || SITES.some(([u]) => u === mail));
  let own = $state(false), text = $state("");
  $effect(() => { if (!known) text = mail; });
  const custom = $derived(own || !known);
  const ok = $derived(/^https:\/\/[a-z0-9.:-]+\/[^{}]*\{url\}[^{}]*$/i.test(text.trim()));
  const set = (v: string) => send({ cmd: "set_settings", settings: { mail_links: v } });
  function pick(v: string) { own = v === "own"; if (!own) set(v); }
</script>

<div class="row" data-k="mailto email e-mail links gmail outlook yahoo default app handler">
  <label for="{uid}-m"><span>E-mail links</span><span class="note">{mail === "ask" ? "Flux asks, then opens the mail app of Windows." : mail === "off" ? "A click on one does nothing." : "A click opens a new message on this website."}</span></label>
  <select id="{uid}-m" class="field" value={custom ? "own" : mail} onchange={(e) => pick(e.currentTarget.value)}>
    <option value="ask">Mail app of Windows</option>{#each SITES as [u, n] (u)}<option value={u}>{n}</option>{/each}<option value="own">Another website…</option><option value="off">Do nothing</option></select>
  {#if custom}<form onsubmit={(e) => { e.preventDefault(); if (ok) { own = false; set(text.trim()); } }}>
    <input class="field mono" bind:value={text} placeholder={"https://mail.example.com/compose?to={url}"} aria-label={"Address of the website, with {url} where the link goes"} spellcheck="false" maxlength="500" />
    <button class="btn" type="submit" disabled={!ok || text.trim() === mail}>{text.trim() === mail ? "Saved" : "Use"}</button></form>{/if}
</div>
<div class="row" data-k="tel phone call links skype app">
  <label for="{uid}-p"><span>Phone links</span><span class="note">{phone === "off" ? "A click on one does nothing." : "Flux asks, then opens the app that makes calls."}</span></label>
  <select id="{uid}-p" class="field" value={phone} onchange={(e) => send({ cmd: "set_settings", settings: { phone_links: e.currentTarget.value as "ask" | "off" } })}>
    <option value="ask">App of Windows</option><option value="off">Do nothing</option></select>
</div>

<style>
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 16px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius) var(--radius) 0 0; }
  .row + .row { border-top: 0; border-radius: 0 0 var(--radius) var(--radius); }
  label { flex: 1; min-width: 200px; display: grid; gap: 2px; }
  .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  select { width: 220px; flex: none; }
  form { display: flex; gap: 8px; width: 100%; } form input { flex: 1; min-width: 0; }
</style>
