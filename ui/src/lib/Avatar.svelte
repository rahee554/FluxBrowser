<script lang="ts" module>
  // The pictures of profiles, drawn on a 40 x 40 disc in the colour of the profile. The names are the list in model.rs (AVATARS).
  // W = light shape, D = dark detail, S = shade of the disc, Y = small warm part.
  type Part = [d: string, fill: "W" | "D" | "S" | "Y", rule?: "evenodd"];
  const dot = (x: number, y: number, r: number) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`;
  const PICS: Record<string, [label: string, parts: Part[]]> = {
    cat: ["Cat", [["M10 9.5c0-.9 1-1.4 1.7-.8L16.5 13h7L28.3 8.7c.7-.6 1.7-.1 1.7.8V22a10 9.5 0 0 1-20 0z", "W"], [dot(16, 21, 1.6) + dot(24, 21, 1.6), "D"], ["M18.4 25h3.2L20 27z", "Y"]]],
    fox: ["Fox", [["M8 9.5c0-1 1.1-1.5 1.9-.9L16 13h8l6.1-4.4c.8-.6 1.9-.1 1.9.9V20L20 32 8 20z", "W"], ["M8 20l7 1 5 11zM32 20l-7 1-5 11z", "S"], [dot(15.5, 19, 1.5) + dot(24.5, 19, 1.5) + dot(20, 29.5, 2), "D"]]],
    bear: ["Bear", [[dot(12, 13, 4.5) + dot(28, 13, 4.5), "W"], [dot(20, 21.5, 11), "W"], [dot(20, 25.5, 4.8), "S"], [dot(15.5, 19.5, 1.6) + dot(24.5, 19.5, 1.6) + dot(20, 24, 1.7), "D"]]],
    panda: ["Panda", [[dot(11.5, 12.5, 4.5) + dot(28.5, 12.5, 4.5), "D"], [dot(20, 21.5, 11), "W"], [dot(15.3, 20.5, 3.4) + dot(24.7, 20.5, 3.4) + dot(20, 25.8, 1.7), "D"], [dot(15.8, 20.2, 1.2) + dot(24.2, 20.2, 1.2), "W"]]],
    owl: ["Owl", [["M10 9l6 3h8l6-3v13a10 10.5 0 0 1-20 0z", "W"], [dot(15.5, 19, 4.3) + dot(24.5, 19, 4.3), "S"], [dot(15.5, 19, 2.2) + dot(24.5, 19, 2.2), "D"], ["M18.2 22.5h3.6L20 26.5z", "Y"]]],
    penguin: ["Penguin", [["M20 7.5c6.5 0 10 5 10 12.5s-3.5 12.5-10 12.5S10 27.5 10 20 13.5 7.5 20 7.5z", "D"], ["M20 17c1.2-3 7-3.5 7 3.5 0 6-3 10-7 10s-7-4-7-10c0-7 5.8-6.5 7-3.5z", "W"], [dot(16.5, 19, 1.4) + dot(23.5, 19, 1.4), "D"], ["M17.5 21.5h5L20 25z", "Y"]]],
    frog: ["Frog", [[dot(13, 14, 5) + dot(27, 14, 5), "W"], ["M20 14c8 0 12 4 12 9s-5 8.5-12 8.5S8 28 8 23s4-9 12-9z", "W"], [dot(13, 13.8, 2.2) + dot(27, 13.8, 2.2), "D"], ["M13 23.5c1.5 2.8 4 4 7 4s5.5-1.2 7-4l1.2.8c-1.7 3.2-4.7 4.8-8.2 4.8s-6.5-1.6-8.2-4.8z", "D"]]],
    robot: ["Robot", [["M19.2 7.5h1.6V13h-1.6z", "W"], [dot(20, 7.5, 2), "Y"], ["M12 12h16a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H12a3 3 0 0 1-3-3V15a3 3 0 0 1 3-3z", "W"], ["M13.5 16.5h13a2.5 2.5 0 0 1 0 6.5h-13a2.5 2.5 0 0 1 0-6.5z", "D"], [dot(15.5, 19.750, 1.5) + dot(24.5, 19.750, 1.5), "W"], ["M16 26h8v1.5h-8z", "S"]]],
    astronaut: ["Astronaut", [[dot(20, 20, 12), "W"], ["M7 18.5h3v5H7zM30 18.5h3v5h-3z", "S"], ["M16 13.5h8a5.5 5.5 0 0 1 5.5 5.5v2a5.5 5.5 0 0 1-5.5 5.5h-8a5.5 5.5 0 0 1-5.5-5.5v-2a5.5 5.5 0 0 1 5.5-5.5z", "D"], ["M14 17.5a3 3 0 0 1 3-2h1.5v1.6H17a1.5 1.5 0 0 0-1.5.9z", "W"]]],
    ninja: ["Ninja", [["M20 8a12 12 0 0 1 0 24 12 12 0 0 1 0-24z", "D"], ["M10 17.5h20a2 2 0 0 1 2 2V21a4 4 0 0 1-4 3.5H12A4 4 0 0 1 8 21v-1.5a2 2 0 0 1 2-2z", "W"], [dot(15.5, 21, 1.7) + dot(24.5, 21, 1.7), "D"]]],
    ghost: ["Ghost", [["M10 19a10 10.5 0 0 1 20 0v12.5l-3.3-2.5-3.4 2.5L20 29l-3.3 2.5-3.4-2.5-3.3 2.5z", "W"], [dot(16, 19, 1.9) + dot(24, 19, 1.9), "D"], [dot(20, 24, 1.5), "S"]]],
    work: ["Work", [["M16 10h8a2 2 0 0 1 2 2v2.5h-2.4v-2.1h-7.2v2.1H14V12a2 2 0 0 1 2-2z", "W"], ["M11 14h18a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H11a2 2 0 0 1-2-2V16a2 2 0 0 1 2-2z", "W"], ["M9 21h22v1.5H9z", "S"], ["M18 19.8h4v4h-4z", "Y"]]],
    study: ["Study", [["M20 10l14 6-14 6-14-6z", "W"], ["M12 20.5l8 3.5 8-3.5V26c-2 2-5 3-8 3s-6-1-8-3z", "W"], ["M31 17.5h1.5V26H31z", "Y"]]],
    game: ["Games", [["M14 13h12c4.5 0 7 6 7 11 0 4.5-4.5 5-6.5 2L24.5 23h-9l-2 3c-2 3-6.5 2.5-6.5-2 0-5 2.5-11 7-11z", "W"], ["M14.2 15.5h1.6V17.2h1.7v1.6h-1.7v1.7h-1.6v-1.7h-1.7v-1.6h1.7z", "D"], [dot(24, 19.3, 1.2) + dot(27, 16.8, 1.2), "Y"]]],
    coffee: ["Coffee", [["M10 16h17v8a6 6 0 0 1-6 6h-5a6 6 0 0 1-6-6z", "W"], ["M27 17.5h1.5a4 4 0 0 1 0 8H26.5V23.5h2a2 2 0 0 0 0-4H27z", "W"], ["M14 8.5c1.5 1.8-1.2 2.8 0 5h1.7c-1.2-2.2 1.5-3.2 0-5zM20 8.5c1.5 1.8-1.2 2.8 0 5h1.7c-1.2-2.2 1.5-3.2 0-5z", "S"]]],
    leaf: ["Leaf", [["M30 9c1.5 13-3 20-11 20-5 0-8-3.5-8-7.5C11 13.5 19 13 30 9z", "W"], ["M9.5 32c2-7 6.5-12 13.5-15.5l.6 1.3C17.5 21.5 13.5 26 11.2 32z", "S"]]],
    rocket: ["Rocket", [["M20 6.5c5 4 6.5 9.5 6 17h-12c-.5-7.5 1-13 6-17z", "W"], ["M13.8 18.5L9.5 24v4.5l5-3zM26.2 18.5l4.3 5.5v4.5l-5-3z", "S"], [dot(20, 16, 2.6), "D"], ["M17 25h6l-3 8z", "Y"]]],
    cart: ["Shopping", [["M12 15h16l1.8 14.5a1.5 1.5 0 0 1-1.5 1.7H11.7a1.5 1.5 0 0 1-1.5-1.7z", "W"], ["M15 18.5V14a5 5 0 0 1 10 0v4.5h-2V14a3 3 0 0 0-6 0v4.5z", "D"]]],
    music: ["Music", [["M16 11l13-3v16.5h-2.5V14l-8 1.9V27H16z", "W"], [dot(14.5, 27, 4) + dot(25, 24.5, 4), "W"]]],
  };
  const INK = { W: "#fff", D: "#1f2128", S: "#00000038", Y: "#ffb73d" };
  export const AVATARS = Object.entries(PICS).map(([k, [l]]) => [k, l] as const);
</script>

<script lang="ts">
  import { onColour } from "./theme";
  import Icon from "./Icon.svelte";

  // `lock`: the padlock of the secret profile, on the corner. Without a picture: the first letter, or the figure for the main tabs.
  let { name = "", color, avatar, size = 20, lock = false }: { name?: string; color?: string | null; avatar?: string | null; size?: number; lock?: boolean } = $props();
  const c = $derived(color ?? "#8a93a3");
  const parts = $derived(avatar ? PICS[avatar]?.[1] : undefined);
</script>

<span class="av" style:width="{size}px" style:height="{size}px" style:--c={c} style:color={onColour(c)} style:font-size="{Math.round(size * 0.46)}px" aria-hidden="true">
  {#if parts}<svg viewBox="0 0 40 40" width={size} height={size}>{#each parts as [d, f]}<path {d} fill={INK[f]} />{/each}</svg>
  {:else if name.trim()}{[...name.trim()][0].toUpperCase()}
  {:else}<Icon name="user" size={Math.round(size * 0.56)} />{/if}
  {#if lock}<i><Icon name="lock" size={Math.max(8, Math.round(size * 0.26))} /></i>{/if}
</span>

<style>
  .av { position: relative; display: grid; place-items: center; flex: none; border-radius: 50%; font-weight: 600; line-height: 1; background: var(--c); transition: background var(--dur); }
  i { position: absolute; right: -3px; bottom: -3px; display: grid; place-items: center; width: 46%; min-width: 13px; aspect-ratio: 1; border-radius: 50%; color: var(--text); background: var(--raised); }
</style>
