<script lang="ts">
  import { hostOf } from "./store.svelte";
  import { send } from "./ipc.svelte";
  import type { Tab } from "./types";
  import OfflineGame from "./OfflineGame.svelte";

  // Shown when a page could not be loaded (Tab.error). Drawn by the chrome: the page view behind it is hidden.
  let { tab }: { tab: Tab } = $props();
  const host = $derived(hostOf(tab.url).replace(/^www\./, ""));
  let net = $state(navigator.onLine), playing = $state(false), ready = $state(false);
  const kind = $derived((tab.error === "failed" && !net) || ready ? "offline" : (tab.error ?? "failed"));
  const TXT: Record<string, [string, string, string[]]> = {
    offline: ["You are offline", "This page opens by itself when the connection is back.", ["Check the network cable, modem or router", "Connect to Wi-Fi again", "Check that airplane mode is off"]],
    not_found: ["This site was not found", "There is no site at this address.", ["Check the address for typing mistakes", "The site may have moved or closed"]],
    refused: ["The site refused to connect", "The server is there, but it did not accept the connection.", ["Try again in a few minutes", "If you use a proxy or VPN, check that it is running"]],
    timeout: ["The site took too long to answer", "It may be busy, or your connection may be slow.", ["Try again in a few minutes", "Check whether other sites open"]],
    failed: ["This page could not be opened", "The site may be down, or the connection was interrupted.", ["Check the address for typing mistakes", "If you use a proxy or VPN, check that it is running"]],
  };
  const t = $derived(TXT[kind] ?? TXT.failed);
  // The page stays while the next load runs: Rust clears the error when a new document arrives. Another address says so.
  let asked = $state(false);
  const loading = $derived(tab.state === "loading"), busy = $derived(asked || loading);
  let failed = $state("");
  $effect(() => { if (!loading) failed = tab.url; });
  const other = $derived(loading && !!failed && tab.url !== failed);
  // A quick second failure still shows for a moment that something was tried.
  function retry() { if (busy) return; asked = true; setTimeout(() => (asked = false), 700); send({ cmd: "reload", id: tab.id }); }
  // A round is not cut short when the connection comes back: the page then waits for a click.
  function back() { net = true; if (playing) { ready = true; return; } if (kind === "offline" || tab.error === "offline" || tab.error === "not_found") retry(); }
</script>

<svelte:window ononline={back} onoffline={() => { net = false; ready = false; }} />

<div class="err" role="alert">
  <!-- A lane of dots that stops at a gap. -->
  {#if kind !== "offline"}<svg class="art" viewBox="0 0 320 120" aria-hidden="true">
    <defs><linearGradient id="lane" x2="1"><stop stop-color="#5b8def" /><stop offset="1" stop-color="#c86bb0" /></linearGradient></defs>
    <path class="lane" d="M12 78C62 78 74 34 128 34" /><path class="lane dead" d="M192 34C246 34 258 78 308 78" />
    <circle class="end" cx="128" cy="34" r="7" /><circle class="end ghost" cx="192" cy="34" r="7" />
    <circle class="run" r="5"><animateMotion dur="2.6s" repeatCount="3" fill="freeze" path="M12 78C62 78 74 34 128 34" keyPoints="0;1;1" keyTimes="0;.7;1" calcMode="linear" /></circle>
    <g class="spark"><path d="M150 20l5 9M160 14v11M170 20l-5 9" /></g>
  </svg>{/if}
  <h1>{other ? "Opening the page" : ready ? "You are back online" : t[0]}</h1>
  <p class="lead">{other ? "This can take a moment." : ready ? "Finish your round, or open the page now." : t[1]}</p>
  <p class="host truncate" title={tab.url}>{host}</p>
  <button class="btn primary go" disabled={busy} onclick={retry}>{busy ? "Trying…" : ready ? "Open the page" : "Try again"}</button>
  {#if kind === "offline"}<OfflineGame bind:playing />{/if}
  <ul style:visibility={other ? "hidden" : null}>{#each t[2] as x}<li>{x}</li>{/each}</ul>
</div>

<style>
  .err { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: safe center; gap: 10px; padding: 24px; overflow-y: auto; text-align: center;
    background: radial-gradient(70% 55% at 50% 30%, color-mix(in srgb, var(--accent) 9%, transparent), transparent), var(--bg); }
  .art { width: min(320px, 80%); fill: none; stroke-linecap: round; margin-bottom: 6px; }
  .lane { stroke: url(#lane); stroke-width: 5; }
  .dead { stroke: var(--border-strong); stroke-dasharray: 1 13; }
  .end { fill: var(--bg); stroke: #c86bb0; stroke-width: 4; } .ghost { stroke: var(--border-strong); }
  .run { fill: #fff; stroke: #5b8def; stroke-width: 3; }
  .spark { stroke: var(--warn); stroke-width: 3; animation: blink 2.6s 3 forwards; }
  @keyframes blink { 0%, 64% { opacity: 0; } 70%, 100% { opacity: 1; } }
  h1 { margin: 0; font-size: 22px; font-weight: 600; }
  p { margin: 0; } .lead { font-size: 14px; color: var(--text-muted); }
  .host { max-width: 90%; padding: 4px 12px; border-radius: var(--r-full); background: var(--surface-2); font-size: 12.5px; color: var(--text-muted); }
  .go { height: 36px; padding: 0 22px; border-radius: var(--r-full); margin: 10px 0 8px; font-weight: 600; }
  ul { margin: 0; padding: 0; list-style: none; display: grid; gap: 4px; font-size: 12.5px; color: var(--text-muted); }
  :global(:root[data-motion="less"]) .run { display: none; } :global(:root[data-motion="less"]) .spark { opacity: 1; }
</style>
