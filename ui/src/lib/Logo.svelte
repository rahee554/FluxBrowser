<script lang="ts">
  let { size = 16, play = false }: { size?: number; /** The bands sweep in when the logo appears. */ play?: boolean } = $props();
  const u = $props.id();
  // Below 24 px the bands are thicker and the gaps wider.
  const [top, mid, foot] = $derived(size < 24
    ? ["M88 18H252L226 84H62Z", "M57 98H200L174 162H31Z", "M31 162H101L72 238H2Z"]
    : ["M94 34H242L214 86H66Z", "M76 106H196L168 158H48Z", "M48 158H102L68 222H14Z"]);
</script>
<svg class:play xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width={size} height={size} aria-hidden="true">
  <defs>
    <linearGradient id="a{u}" x1="66" x2="242" y1="0" y2="0" gradientUnits="userSpaceOnUse"><stop stop-color="#8b5cff"/><stop offset="1" stop-color="#4f7bff"/></linearGradient>
    <linearGradient id="b{u}" x1="48" x2="196" y1="0" y2="0" gradientUnits="userSpaceOnUse"><stop stop-color="#4f7bff"/><stop offset="1" stop-color="#1fc8ff"/></linearGradient>
  </defs>
  <path d={top} fill="url(#a{u})"/><path d={mid} fill="url(#b{u})"/><path d={foot} fill="#5a45e6"/>
</svg>

<style>
  svg { overflow: visible; }
  /* The bands flow in along their own slant, one after the other, and settle. */
  .play path { animation: flow 560ms cubic-bezier(0.22, 1.3, 0.36, 1) backwards; }
  .play path:nth-of-type(2) { animation-delay: 80ms; }
  .play path:nth-of-type(3) { animation-delay: 160ms; }
  @keyframes flow { from { opacity: 0; transform: translateX(-90px); } 45% { opacity: 1; } }
</style>
