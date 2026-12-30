<script lang="ts">
  import { onMount } from "svelte";
  import type { LocalServer } from "./types";
  import { newTab } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import { tools } from "./tools.svelte";
  import Icon from "./Icon.svelte";

  // What listens on this computer. Programs that build sites come first; Flux asks Windows and connects to none of them.
  const ask = () => send({ cmd: "local_servers" });
  onMount(() => { ask(); const t = setInterval(() => { if (!document.hidden) ask(); }, 4000); return () => clearInterval(t); });
  const WEB = /^(node|bun|deno|php|php-cgi|python\w*|ruby|java|javaw|dotnet|cargo|caddy|nginx|httpd|apache\w*|hugo|vite|esbuild|go|air|com\.docker\S*|docker\S*|wslrelay|iisexpress|uvicorn|gunicorn|frankenphp|herd|laragon)(\.exe)?$/i;
  const NOT = new Set([22, 135, 139, 445, 1433, 3306, 3389, 5040, 5432, 6379, 11211, 27017]);
  const likely = (s: LocalServer) => (WEB.test(s.process) || [80, 443, 3000, 4200, 5000, 5173, 8000, 8080, 8888].includes(s.port)) && !NOT.has(s.port);
  let all = $state(false);
  const list = $derived((tools.servers ?? []).filter((s) => all || likely(s)).sort((a, b) => +likely(b) - +likely(a) || a.port - b.port));
  const rest = $derived((tools.servers ?? []).filter((s) => !likely(s)).length);
  const url = (s: LocalServer) => `${s.port === 443 || s.port === 8443 ? "https" : "http"}://localhost${s.port === 80 || s.port === 443 ? "" : `:${s.port}`}/`;
</script>

<div class="list">
  {#each list as s (s.port + ":" + s.pid)}
    <div class="row"><b>{s.port}</b><span class="tx"><span class="truncate">{s.process.replace(/\.exe$/i, "") || "Unknown program"}</span><span class="help">{s.open ? "Other devices in your network can reach it" : "Only this computer"}</span></span>
      <button class="btn" onclick={() => newTab(url(s))}><Icon name="forward" size={14} />Open</button></div>
  {:else}{#if tools.servers}<p class="empty">No web server is running on this computer.</p>{/if}{/each}
  {#if rest}<button class="btn quiet more" onclick={() => (all = !all)}>{all ? "Show only web servers" : `Show ${rest} more programs that listen`}</button>{/if}
</div>

<style>
  .list { flex: 1; overflow: auto; padding: 4px 10px 10px; display: flex; flex-direction: column; }
  .row { display: flex; align-items: center; gap: 14px; min-height: 44px; padding: 4px; border-bottom: 1px solid var(--border); } b { width: 52px; font-size: 14px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .tx { flex: 1; min-width: 0; display: grid; font-size: 13px; } .help { font-size: 12px; color: var(--text-muted); } .row .btn { display: flex; align-items: center; gap: 5px; }
  .empty { margin: auto; color: var(--text-faint); } .more { align-self: center; margin-top: 8px; }
</style>
