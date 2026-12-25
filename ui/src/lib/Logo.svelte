<script lang="ts">
  let { size = 16 }: { size?: number } = $props();
  const u = $props.id();
  // Below 24 px the bands are thicker and the gaps wider.
  const [top, mid, foot] = $derived(size < 24
    ? ["M88 18H252L226 84H62Z", "M57 98H200L174 162H31Z", "M31 162H101L72 238H2Z"]
    : ["M94 34H242L214 86H66Z", "M76 106H196L168 158H48Z", "M48 158H102L68 222H14Z"]);
</script>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width={size} height={size} aria-hidden="true">
  <defs>
    <linearGradient id="a{u}" x1="66" x2="242" y1="0" y2="0" gradientUnits="userSpaceOnUse"><stop stop-color="#8b5cff"/><stop offset="1" stop-color="#4f7bff"/></linearGradient>
    <linearGradient id="b{u}" x1="48" x2="196" y1="0" y2="0" gradientUnits="userSpaceOnUse"><stop stop-color="#4f7bff"/><stop offset="1" stop-color="#1fc8ff"/></linearGradient>
  </defs>
  <path d={top} fill="url(#a{u})"/><path d={mid} fill="url(#b{u})"/><path d={foot} fill="#5a45e6"/>
</svg>
