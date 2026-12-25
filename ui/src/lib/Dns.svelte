<script lang="ts">
  import { app } from "./store.svelte";
  import { send } from "./ipc.svelte";

  // Which DNS server looks up the names of sites. The lookups to a chosen server are encrypted (DNS over HTTPS).
  const KNOWN: [string, string, string][] = [
    ["https://cloudflare-dns.com/dns-query", "Cloudflare (1.1.1.1)", "Fast. Cloudflare says it does not sell or use your lookups for ads."],
    ["https://dns.google/dns-query", "Google (8.8.8.8)", "Run by Google."],
    ["https://dns.quad9.net/dns-query", "Quad9 (9.9.9.9)", "Blocks known harmful sites."],
    ["https://dns.adguard-dns.com/dns-query", "AdGuard", "Blocks ads and trackers."],
    ["https://family.cloudflare-dns.com/dns-query", "Cloudflare for Families", "Blocks harmful and adult sites."],
  ];
  const uid = $props.id();
  const cur = $derived(app.s.settings.dns_server ?? "");
  const known = $derived(KNOWN.find((k) => k[0] === cur));
  let own = $state(false), text = $state("");
  const set = (v: string | null) => send({ cmd: "set_settings", settings: { dns_server: v } });
  const custom = $derived(own || (!!cur && !known));
  $effect(() => { if (cur && !known) text = cur; });
  const ok = $derived(/^https:\/\/[^\s/@]+\.[^\s@]+$/i.test(text.trim()));
  function pick(v: string) { own = v === "own"; if (!own) set(v || null); }
  // The server is read when Flux starts.
  const atStart = (window as { fluxDns?: string }).fluxDns ??= app.s.settings.dns_server ?? "";
</script>

<div class="row" class:two={custom} data-k="dns secure cloudflare google quad9 adguard server">
  <label for="{uid}-s"><span>DNS server</span><span class="note">{custom ? "The DNS-over-HTTPS address from your provider." : known ? known[2] : "Finds the address of a site. Normally the one from your network. A server chosen here is asked over an encrypted connection."}{#if cur !== atStart}{" "}<b role="status">Restart Flux to use the change.</b>{/if}</span></label>
  <select id="{uid}-s" class="field" value={custom ? "own" : cur} onchange={(e) => pick(e.currentTarget.value)}>
    <option value="">From my network</option>{#each KNOWN as [v, n] (v)}<option value={v}>{n}</option>{/each}<option value="own">Another server…</option></select>
  {#if custom}<form onsubmit={(e) => { e.preventDefault(); if (ok) { own = false; set(text.trim()); } }}>
    <input class="field" bind:value={text} placeholder="https://dns.example.com/dns-query" aria-label="Address of the DNS server" spellcheck="false" maxlength="300" />
    <button class="btn" type="submit" disabled={!ok || text.trim() === cur}>{text.trim() === cur ? "Saved" : "Use"}</button></form>{/if}
</div>

<style>
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 16px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-radius: var(--radius); }
  label { flex: 1; min-width: 200px; display: grid; gap: 2px; }
  .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); } .note b { color: var(--warn); font-weight: 600; }
  select { width: 200px; flex: none; }
  form { display: flex; gap: 8px; width: 100%; }
</style>
