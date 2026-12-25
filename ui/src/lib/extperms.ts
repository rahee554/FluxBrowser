// What an extension may do, in the words people know from other browsers. Harmless permissions are left out here
// and stay readable under "Details".
const SAY: Record<string, string> = {
  tabs: "See the pages you have open", history: "Read and change your browsing history", topSites: "See the sites you visit most",
  webNavigation: "See the pages you go to", bookmarks: "Read and change bookmarks", cookies: "Read and change cookies on its sites",
  downloads: "Manage your downloads", "downloads.open": "Open files you downloaded", clipboardRead: "Read what you copy", clipboardWrite: "Change what you copy",
  geolocation: "Know where you are", nativeMessaging: "Talk to other apps on this computer", notifications: "Show notifications",
  management: "Manage your other extensions", privacy: "Change privacy settings", proxy: "Change how you connect to the internet",
  debugger: "Take full control of pages, like developer tools", webRequest: "See the network requests of its sites", webRequestBlocking: "Change or block network requests",
  declarativeNetRequest: "Block content on pages", declarativeNetRequestWithHostAccess: "Block content on its sites", desktopCapture: "Record your screen", tabCapture: "Record a tab",
  identity: "Know your account's email", "identity.email": "Know your account's email", browsingData: "Clear your browsing data", contentSettings: "Change what sites are allowed to do",
  userScripts: "Run scripts you add", readingList: "Read and change your reading list", sessions: "See recently closed tabs", pageCapture: "Save pages",
};
/** Permissions that deserve a second look come first and are marked. */
const STRONG = new Set(["debugger", "nativeMessaging", "proxy", "management", "history", "cookies", "clipboardRead", "desktopCapture", "webRequest", "webRequestBlocking", "privacy"]);

export interface Can { text: string; strong: boolean }

export function site(h: string): string {
  const m = /^(?:\*|https?|wss?|ftp|file):\/\/([^/]*)/.exec(h);
  return (m?.[1] ?? h).replace(/^\*\./, "").replace(/:\*$/, "") || h;
}
const every = (h: string) => h === "<all_urls>" || /^(\*|https?):\/\/\*(\/|$)/.test(h);

export function abilities(permissions: string[], hosts: string[]): Can[] {
  const out: Can[] = [];
  const sites = [...new Set(hosts.filter((h) => !every(h)).map(site))];
  if (hosts.some(every)) out.push({ text: "Read and change everything you see and type on all websites", strong: true });
  else if (sites.length) out.push({ text: `Read and change what you see on ${sites.slice(0, 3).join(", ")}${sites.length > 3 ? ` and ${sites.length - 3} more` : ""}`, strong: false });
  const said = new Set<string>();
  for (const p of permissions) {
    const text = SAY[p]; // "(optional)" ones are asked for later and only listed under Details
    if (text && !said.has(text)) { said.add(text); out.push({ text, strong: STRONG.has(p) }); }
  }
  return out.sort((a, b) => +b.strong - +a.strong);
}
