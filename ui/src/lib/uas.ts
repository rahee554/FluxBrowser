// User agents one can choose without typing. Chromium-based ones carry the version of the engine that runs now,
// so that a site does not see an old browser. Firefox comes from Rust (`ua_firefox`), which looks for the present one now
// and then; Safari and Samsung Internet come with Flux. The versions here are the same as in apps/desktop/src/ua.rs.
import { app } from "./store.svelte";
const V = `${/Chrome\/(\d+)/.exec(navigator.userAgent)?.[1] ?? "143"}.0.0.0`;
const WIN = "Windows NT 10.0; Win64; x64", MAC = "Macintosh; Intel Mac OS X 10_15_7", AND = "Linux; Android 10; K";
const chrome = (os: string, tail = "") => `Mozilla/5.0 (${os}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${V}${/Android/.test(os) ? " Mobile" : ""} Safari/537.36${tail}`;
const apple = (os: string, mobile = false) => `Mozilla/5.0 (${os}) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.3 ${mobile ? "Mobile/15E148 Safari/604.1" : "Safari/605.1.15"}`;

const fox = (os: string, gecko?: boolean) => { const v = app.s.ua_firefox || 162; return `Mozilla/5.0 (${os}; rv:${v}.0) Gecko/${gecko ? `${v}.0` : "20100101"} Firefox/${v}.0`; };

export interface UaTemplate { label: string; ua: string }
export const uaGroups = (): { name: string; list: UaTemplate[] }[] => [
  { name: "Computer", list: [
    { label: "Chrome on Windows", ua: chrome(WIN) }, { label: "Edge on Windows", ua: chrome(WIN, ` Edg/${V}`) }, { label: "Firefox on Windows", ua: fox(WIN) },
    { label: "Safari on Mac", ua: apple(MAC) }, { label: "Chrome on Mac", ua: chrome(MAC) }, { label: "Firefox on Mac", ua: fox("Macintosh; Intel Mac OS X 10.15") },
    { label: "Chrome on Linux", ua: chrome("X11; Linux x86_64") }, { label: "Firefox on Linux", ua: fox("X11; Linux x86_64") }, { label: "Chromebook", ua: chrome("X11; CrOS x86_64 14541.0.0") },
  ] },
  { name: "Phone and tablet", list: [
    { label: "Safari on iPhone", ua: apple("iPhone; CPU iPhone OS 18_7 like Mac OS X", true) }, { label: "Safari on iPad", ua: apple("iPad; CPU OS 18_7 like Mac OS X", true) },
    { label: "Chrome on Android", ua: chrome(AND) }, { label: "Chrome on an Android tablet", ua: chrome(AND).replace(" Mobile", "") }, { label: "Firefox on Android", ua: fox("Android 14; Mobile", true) },
    { label: "Samsung Internet", ua: `Mozilla/5.0 (${AND}) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/30.0 Chrome/143.0.0.0 Mobile Safari/537.36` },
  ] },
  { name: "Other", list: [
    { label: "Smart TV", ua: "Mozilla/5.0 (SMART-TV; LINUX; Tizen 7.0) AppleWebKit/537.36 (KHTML, like Gecko) 94.0.4606.31/7.0 TV Safari/537.36" },
    { label: "Googlebot", ua: "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)" }, { label: "Bingbot", ua: "Mozilla/5.0 (compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm)" },
    { label: "Internet Explorer 11", ua: "Mozilla/5.0 (Windows NT 10.0; WOW64; Trident/7.0; rv:11.0) like Gecko" }, { label: "Text only (Lynx)", ua: "Lynx/2.9.2 libwww-FM/2.14 SSL-MM/1.4.1" },
  ] },
];
export const uaAll = () => uaGroups().flatMap((g) => g.list);
/** A short name for a user agent: the user's own name first, then the template. */
export const uaName = (ua: string | null | undefined, own: { name: string; ua: string }[] = []) =>
  !ua ? "Normal" : own.find((x) => x.ua === ua)?.name ?? uaAll().find((x) => x.ua === ua)?.label ?? "Custom";
