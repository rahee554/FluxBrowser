import { app } from "./store.svelte";
import type { DeveloperSettings } from "./types";

/** Developer Mode: a Settings switch, off by default. Reading these inside a component is reactive,
 *  because they read the live `app.s.settings`. */
export const dev = {
  get on(): boolean {
    return !!app.s.settings.developer_mode;
  },
};
/** Is one Developer Mode feature switched on? Always false while Developer Mode is off. */
export const feat = (k: keyof DeveloperSettings): boolean => dev.on && !!app.s.settings.developer?.[k];

/** Every Developer Mode feature, each with its own switch. The Dev panel and Settings > Developer read this list. */
export const FEATURES: { key: keyof DeveloperSettings; label: string; note: string }[] = [
  { key: "devtools_shortcut", label: "DevTools", note: "Inspect elements, network and console. Press F12, or right-click a page and choose Inspect." },
  { key: "responsive_toolbar", label: "Device mode", note: "Show a page at the size of a phone or tablet." },
  { key: "dock", label: "Developer dock", note: "Request rules, network conditions and cookies beside the page." },
  { key: "request_rules", label: "Request rules", note: "Block, change or redirect requests." },
  { key: "network_console_panels", label: "Network conditions", note: "Slow or offline network and no cache, for one tab. Agents also use it to record requests." },
  { key: "cookie_tools", label: "Cookie tools", note: "List, edit, import and export cookies. Never in private tabs." },
  { key: "isolated_accounts", label: "Isolated sessions", note: "Give a tab its own cookies, storage and sign-ins, so you can use one site as several people at once. Each session can have its own proxy." },
  { key: "per_tab_ua", label: "User agent per tab", note: "Use another user agent in one tab or one session." },
  { key: "load_unpacked_extensions", label: "Load unpacked extensions", note: "Install an extension from a folder on this computer." },
  { key: "agent_control", label: "Agent control", note: "Let AI agents and other programs on this computer use Flux." },
  { key: "debug_port", label: "Debugging port", note: "Let your own Playwright or Puppeteer scripts connect. It has no password. Applies after a restart." },
];

/** The one word for a separate set of cookies, storage and sign-ins. Only Developer Mode shows it. */
export const acct = "session";
export const Acct = "Session";
