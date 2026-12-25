import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// One build for the one browser. Developer Mode is a runtime switch: its panels are lazy chunks that load only when used.
export default defineConfig({
  base: "./",
  plugins: [svelte()],
  // Only names that no code of ours can have: the bundler drops unused calls to ANY function with these names
  // ("text" was here once and removed every label in Settings).
  build: { rolldownOptions: { treeshake: { manualPureFunctions: ["from_html", "from_svg", "from_mathml", "from_tree"] } }, outDir: "dist", target: "chrome130", assetsInlineLimit: 0 },
  server: { port: 5173, strictPort: true },
});
