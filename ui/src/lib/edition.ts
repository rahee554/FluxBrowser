import { app } from "./store.svelte";
import { MediaQuery } from "svelte/reactivity";
import type { BarButton, DeveloperSettings, DevtoolsSide, InterfaceSettings } from "./types";

/** Developer Mode: a Settings switch, off by default. Reading these inside a component is reactive,
 *  because they read the live `app.s.settings`. */
export const dev = {
  get on(): boolean {
    return !!app.s.settings.developer_mode;
  },
};
/** Is one Developer Mode feature switched on? While Developer Mode is off only WebView2's own DevTools work (Inspect, F12), as in Chrome. */
export const feat = (k: keyof DeveloperSettings): boolean => dev.on ? !!app.s.settings.developer?.[k] : k === "devtools_shortcut";

/** Every Developer Mode feature, each with its own switch. The Dev panel and Settings > Developer read this list. */
export const FEATURES: { key: keyof DeveloperSettings; label: string; note: string }[] = [
  { key: "devtools_shortcut", label: "DevTools", note: "Inspect elements, network and console. They open beside the page. Press F12, or right-click a page and choose Inspect." },
  { key: "responsive_toolbar", label: "Device mode", note: "Show a page at the size of a phone or tablet." },
  { key: "dock", label: "Developer dock", note: "Request rules, network conditions and cookies beside the page." },
  { key: "request_rules", label: "Request rules", note: "Block, change or redirect requests, or stop each one to look at it and edit it." },
  { key: "network_console_panels", label: "Network conditions", note: "Slow or offline network and no cache, for one tab. Agents also use it to record requests." },
  { key: "page_tools", label: "Page tools", note: "Point at a part of a page and ask an agent for a change, see what just happened, compare before and after, find out what makes a page slow, save points, scripts you keep, and the servers on this computer." },
  { key: "cookie_tools", label: "Cookie tools", note: "List, edit, import and export cookies. Never in private tabs." },
  { key: "isolated_accounts", label: "Isolated sessions", note: "Give a tab its own cookies, storage and sign-ins, so you can use one site as several people at once. Each session can have its own proxy." },
  { key: "per_tab_ua", label: "User agent per tab", note: "Use another user agent in one tab or one session." },
  { key: "per_tab_dns", label: "DNS server per tab", note: "Let one tab ask another DNS server. Right-click a tab to choose it." },
  { key: "load_unpacked_extensions", label: "Load unpacked extensions", note: "Install an extension from a folder on this computer." },
  { key: "agent_control", label: "AI Agent Control", note: "Let AI agents and other programs on this computer use Flux." },
  { key: "debug_port", label: "Debugging port", note: "Let your own Playwright or Puppeteer scripts connect. It has no password. Applies after a restart." },
];

/** How the window looks (Settings > Appearance). */
export const look = (): InterfaceSettings => ({ corners: "soft", density: "normal", tab_width: 240, motion: "full", tab_preview: true, toast_place: "top_right", toast_stay: "normal", main_color: "#f26b21", main_avatar: null, hidden: [], ...app.s.settings.interface });
/** Windows is set to show no animations (Settings of Windows > Accessibility > Visual effects). */
export const windowsCalm = new MediaQuery("prefers-reduced-motion: reduce", false);
/** No animations now: switched off here, or in Windows unless Flux is told to show them all the same. */
export const calm = (): boolean => { const m = look().motion; return m === "less" || (m !== "always" && windowsCalm.current); };
/** Is this button in the bars? */
export const shows = (b: BarButton): boolean => !app.s.settings.interface?.hidden?.includes(b);
export const BUTTONS: { key: BarButton; label: string; needs?: () => boolean }[] = [
  { key: "forward", label: "Forward" }, { key: "reload", label: "Reload" }, { key: "star", label: "Bookmark star" }, { key: "shield", label: "Ad blocking" }, { key: "extensions", label: "Extensions" },
  { key: "sidebar", label: "Sidebar", needs: () => dev.on }, { key: "session", label: "Session of the tab", needs: () => feat("isolated_accounts") },
  { key: "device", label: "Device mode", needs: () => feat("responsive_toolbar") }, { key: "dock", label: "Developer dock", needs: () => feat("dock") },
];

/** Where DevTools open: value, name, icon. */
export const DT_SIDES: [DevtoolsSide, string, string][] = [["right", "Right", "dockr"], ["bottom", "Bottom", "dock"], ["left", "Left", "sidebar"], ["window", "Own window", "popout"]];

/** The one word for a separate set of cookies, storage and sign-ins. Only Developer Mode shows it. */
export const acct = "session";
export const Acct = "Session";
