import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

// Syntax that Svelte 5 still supports and will drop later (task UI-6 in docs/tasks/REGISTRY.md).
const LATER = ["const_tag_deprecated", "class_directive_deprecated", "action_deprecated"];

export default { preprocess: vitePreprocess(), compilerOptions: { warningFilter: (w) => !LATER.includes(w.code) } };
