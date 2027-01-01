import { app } from "./store.svelte";
import { MediaQuery } from "svelte/reactivity";
import type { BarButton, DeveloperSettings, DevtoolsSide, InterfaceSettings, PinnedTool } from "./types";

/** Developer Mode: a Settings switch, off by default. Reading these inside a component is reactive,
 *  because they read the live `app.s.settings`. */
export const dev = {
  get on(): boolean {
    return !!app.s.settings.developer_mode;
  },
};
/** Is one Developer Mode feature switched on? While Developer Mode is off only WebView2's own DevTools work (Inspect, F12), as in Chrome, and isolated tabs when they are switched on for normal use. */
export const feat = (k: keyof DeveloperSettings): boolean => (k === "isolated_accounts" && !!app.s.settings.isolated_tabs) || (dev.on ? !!app.s.settings.developer?.[k] : k === "devtools_shortcut");

/** Every Developer Mode feature, each with its own switch. The Dev panel and Settings > Developer read this list. */
export const FEATURES: { key: keyof DeveloperSettings; label: string; note: string }[] = [
  { key: "devtools_shortcut", label: "DevTools", note: "Inspect elements, network and console. They open beside the page. Press F12, or right-click a page and choose Inspect." },
  { key: "responsive_toolbar", label: "Device mode", note: "Show a page at the size of a phone or tablet." },
  { key: "dock", label: "Developer dock", note: "The panel beside the page that holds the tools below." },
  { key: "interceptor", label: "Interceptor", note: "See every request of a tab and save them, or stop each one to read, change, answer or drop it." },
  { key: "api_client", label: "API client", note: "Send your own requests to an API and check the answers, with variables and saved requests." },
  { key: "json_view", label: "Pretty JSON", note: "Show a page that is only JSON as a tree you can fold, search and copy from." },
  { key: "request_rules", label: "Request rules", note: "Always block, change, redirect, delay or answer certain requests." },
  { key: "network_console_panels", label: "Network conditions", note: "Slow or offline network and no cache, for one tab. Agents also use it to record requests." },
  { key: "page_tools", label: "Page tools", note: "Point at a part of a page and ask an agent for a change, see what just happened, compare before and after, find out what makes a page slow, save points, scripts you keep, and the servers on this computer." },
  { key: "cookie_tools", label: "Cookie tools", note: "List, edit, import and export cookies. Never in private tabs." },
  { key: "isolated_accounts", label: "Isolated sessions", note: "Give a tab its own cookies, storage and sign-ins, so you can use one site as several people at once. Each session can have its own proxy." },
  { key: "per_tab_ua", label: "User agent per tab", note: "Use another user agent in one tab or one session." },
  { key: "per_tab_dns", label: "DNS server per tab", note: "Let one tab ask another DNS server. Right-click a tab to choose it." },
  { key: "load_unpacked_extensions", label: "Load unpacked extensions", note: "Install an extension from a folder on this computer." },
  { key: "agent_control", label: "AI Agent Control", note: "Let AI agents and other programs on this computer use Flux." },
  { key: "debug_port", label: "Debugging port", note: "Let your own Playwright or Puppeteer scripts connect. It has no password. Opens after a restart, for that run." },
];

/** How the window looks (Settings > Appearance). */
export const look = (): InterfaceSettings => ({ corners: "soft", density: "normal", tab_width: 240, motion: "full", tab_preview: true, private_picture: "hide", toast_place: "bottom_right", toast_stay: "normal", tab_switch: "order", main_color: "#4f7fe0", main_avatar: null, hidden: RARE, pinned: [], ...app.s.settings.interface });
/** Windows is set to show no animations (Settings of Windows > Accessibility > Visual effects). */
export const windowsCalm = new MediaQuery("prefers-reduced-motion: reduce", false);
/** No animations now: switched off here, or in Windows unless Flux is told to show them all the same. */
export const calm = (): boolean => { const m = look().motion; return m === "less" || (m !== "always" && windowsCalm.current); };
/** Is this button in the bars? */
export const shows = (b: BarButton): boolean => !look().hidden.includes(b);
/** Hidden until the user asks for them (model.rs `RARE`). */
export const RARE: BarButton[] = ["device", "dock", "split"];
export const BUTTONS: { key: BarButton; label: string; needs?: () => boolean }[] = [
  { key: "forward", label: "Forward" }, { key: "reload", label: "Reload" }, { key: "star", label: "Bookmark star" }, { key: "shield", label: "Ad blocking" }, { key: "split", label: "Split view" }, { key: "extensions", label: "Extensions" },
  { key: "profiles", label: "Main and profiles", needs: () => app.s.sessions.some((s) => s.space) },
  { key: "sidebar", label: "Sidebar", needs: () => dev.on }, { key: "session", label: "Name of an isolated tab", needs: () => feat("isolated_accounts") },
  { key: "device", label: "Device mode", needs: () => feat("responsive_toolbar") }, { key: "dock", label: "Developer dock", needs: () => feat("dock") },
];

/** Tools that can have a button of their own in the main bar (Settings > Developer). All but the first two are tabs of the dock. */
export const TOOLS: { id: PinnedTool; label: string; icon: string; key: keyof DeveloperSettings }[] = [
  { id: "isolated_tab", label: "New isolated tab", icon: "plus-session", key: "isolated_accounts" }, { id: "devtools", label: "DevTools", icon: "code", key: "devtools_shortcut" },
  { id: "api", label: "API client", icon: "send", key: "api_client" }, { id: "intercept", label: "Interceptor", icon: "intercept", key: "interceptor" }, { id: "rules", label: "Request rules", icon: "rules", key: "request_rules" },
  { id: "conditions", label: "Conditions", icon: "gauge", key: "network_console_panels" }, { id: "cookies", label: "Cookies", icon: "cookie", key: "cookie_tools" },
  { id: "agents", label: "Agents", icon: "agent", key: "agent_control" }, { id: "ask", label: "Point and ask", icon: "pointer", key: "page_tools" }, { id: "moment", label: "What happened", icon: "history", key: "page_tools" },
  { id: "check", label: "Page check", icon: "check", key: "page_tools" }, { id: "points", label: "Save points", icon: "save", key: "page_tools" }, { id: "scripts", label: "Scripts", icon: "play", key: "page_tools" }, { id: "servers", label: "Servers", icon: "server", key: "page_tools" },
];
const inDock = (id: PinnedTool) => id !== "isolated_tab" && id !== "devtools";
/** Can this tool be used now? */
export const usable = (t: (typeof TOOLS)[number]): boolean => (dev.on || t.id === "isolated_tab") && feat(t.key) && (!inDock(t.id) || feat("dock"));
export const pinned = (id: PinnedTool): boolean => !!app.s.settings.interface?.pinned?.includes(id) && TOOLS.some((t) => t.id === id && usable(t));

/** Where DevTools open: value, name, icon. */
export const DT_SIDES: [DevtoolsSide, string, string][] = [["right", "Right", "dockr"], ["bottom", "Bottom", "dock"], ["left", "Left", "sidebar"], ["window", "Own window", "popout"]];

/** The one word for a separate set of cookies, storage and sign-ins. */
export const acct = "session";
export const Acct = "Session";
