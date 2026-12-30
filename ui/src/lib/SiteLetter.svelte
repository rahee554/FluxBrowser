<script lang="ts">
  import { hostOf } from "./store.svelte";
  // A site without its icon: its first letter on a colour that stays the same for that site.
  let { name, size = 28 }: { name: string; size?: number } = $props();
  const host = $derived((hostOf(name) || name).replace(/^www\./, ""));
  const hue = $derived([...host].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7));
</script>

<span aria-hidden="true" style:--h={hue} style:width="{size}px" style:height="{size}px" style:font-size="{size * 0.46}px">{host[0]?.toUpperCase() ?? "?"}</span>

<style>
  span { flex: none; display: grid; place-items: center; border-radius: 28%; font-weight: 600; color: light-dark(hsl(var(--h) 45% 32%), hsl(var(--h) 60% 80%)); background: light-dark(hsl(var(--h) 55% 90%), hsl(var(--h) 26% 27%)); }
</style>
