<script lang="ts">
  import { jsonView } from "./jsonview.js";
  // An answer: JSON as a tree, everything else as text.
  let { text, kind = "" }: { text: string; kind?: string } = $props();
  const json = $derived(/json/i.test(kind) || /^\s*[[{]/.test(text));
  let wrong = $state("");
  const draw = (el: HTMLElement) => { wrong = jsonView(el, text) ?? ""; };
</script>

{#if json && text.trim()}{#key text}<div class="json" class:gone={!!wrong} {@attach draw}></div>{/key}{/if}
{#if !json || wrong || !text.trim()}{#if wrong && /json/i.test(kind)}<p class="note">This is not valid JSON: {wrong}</p>{/if}<pre>{text || "(empty)"}</pre>{/if}

<style>
  .json { --jv-scheme: inherit; --jv-top: 0px; --jv-bg: var(--bar); --jv-text: var(--text); --jv-dim: var(--text-muted); --jv-line: var(--border); --jv-hover: var(--surface-2); --jv-accent: var(--accent); --jv-mono: var(--mono); user-select: text; }
  .gone { display: none; }
  pre { margin: 0; padding: 8px 12px; font: 12px/1.55 var(--mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .note { margin: 0; padding: 8px 12px 0; font-size: 12px; color: var(--warn); }
</style>
