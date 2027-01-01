import type { LoadError } from "./types";

/** What ErrorPage says: title, one sentence, what to try, and the code under it. */
export interface Trouble { title: string; say: string; tips: string[]; code: string }

const WAIT = "Try again in a few minutes", TYPO = "Check the address for typing mistakes", VPN = "If you use a proxy or VPN, check that it is running";
const SIGN = "Sign in to the site, or use another account", OWNER = "If it goes on, tell the owner of the site";
const denied = (h: string) => `Access to ${h} was denied`, broken = (h: string) => `${h} is not working right now`;

const NET: Record<string, (host: string) => Trouble> = {
  offline: () => ({ title: "You are offline", say: "This page opens by itself when the connection is back.", tips: ["Check the network cable, modem or router", "Connect to Wi-Fi again", "Check that airplane mode is off"], code: "" }),
  not_found: () => ({ title: "This site was not found", say: "There is no site at this address.", tips: [TYPO, "The site may have moved or closed", "An ad blocker or filter in your network can hide a site too"], code: "NAME NOT FOUND" }),
  refused: () => ({ title: "The site refused to connect", say: "The server is there, but it did not accept the connection.", tips: [WAIT, VPN], code: "CONNECTION REFUSED" }),
  timeout: () => ({ title: "The site took too long to answer", say: "It may be busy, or your connection may be slow.", tips: [WAIT, "Check whether other sites open"], code: "TIMED OUT" }),
  failed: () => ({ title: "This page could not be opened", say: "The site may be down, or the connection was interrupted.", tips: [TYPO, VPN], code: "CONNECTION FAILED" }),
  blocked: (h) => ({ title: denied(h), say: "The ad blocker of Flux stopped this page: its address is on a list of ad and tracking addresses.", tips: ["“Open anyway” switches the ad blocker off for this site", "To switch it on again, click the shield beside the address bar"], code: "HTTP ERROR 403, BLOCKED BY FLUX" }),
  network_blocked: (h) => ({ title: denied(h), say: "Your network blocks this site. Flux did not block it.", tips: ["An ad blocker or filter in your router or DNS server does this", "Allow the site there, or ask who runs the network", "Or choose another DNS server in Settings, Privacy and security"], code: "BLOCKED BY YOUR NETWORK" }),
};

// Error statuses of servers, when no page of the site comes with them.
const HTTP: Record<number, (host: string) => [string, string, string[]]> = {
  400: () => ["The site did not understand the request", "The address may be incomplete, or the cookies of the site are damaged.", [TYPO, "Clear the data of this site, then sign in again"]],
  401: (h) => [denied(h), "You must sign in to view this page.", [SIGN]],
  402: (h) => [denied(h), "The site asks for a payment before it shows this page.", [SIGN]],
  403: (h) => [denied(h), "You don't have the user rights to view this page.", [SIGN, "If you use a proxy or VPN, the site may refuse it"]],
  404: () => ["This page was not found", "The site has no page at this address.", [TYPO, "The page may have moved"]],
  405: () => ["This page cannot be opened like this", "The site does not allow this kind of request here.", ["Go back and use the button or form of the site"]],
  406: () => ["This page cannot be shown", "The site has no version of it that a browser can show.", [OWNER]],
  407: () => ["Your proxy asks you to sign in", "The proxy did not let this request through.", ["Check the proxy and its sign-in", "Ask who runs the network"]],
  408: () => ["The site stopped waiting", "The request took too long to arrive.", ["Check your connection, then refresh"]],
  409: () => ["The site could not finish this", "Something else changed at the same time.", ["Refresh the page, then try again"]],
  410: () => ["This page is gone", "The site removed it for good.", ["Look for it from the start page of the site"]],
  413: () => ["That was too large", "The site does not accept this much at once.", ["Send a smaller file"]],
  414: () => ["This address is too long", "The site does not accept it.", ["Open the page from the site instead of the link"]],
  415: () => ["The site does not accept this file", "It is of a kind the site does not know.", ["Try another file format"]],
  421: (h) => [broken(h), "The request reached a server that is not in charge of this site.", [WAIT]],
  429: () => ["Too many requests", "The site asks you to slow down.", ["Wait a few minutes, then refresh"]],
  431: () => ["The site could not read the request", "Its cookies may have grown too large.", ["Clear the data of this site, then sign in again"]],
  451: (h) => [denied(h), "The site may not show this page for legal reasons, perhaps only in your country.", []],
  500: (h) => [broken(h), "Something went wrong on the server.", [WAIT, OWNER]],
  501: (h) => [broken(h), "The server cannot do what was asked.", [OWNER]],
  502: (h) => [broken(h), "One server of the site got no valid answer from another.", [WAIT]],
  503: (h) => [broken(h), "It is too busy, or closed for maintenance.", [WAIT]],
  504: (h) => [broken(h), "One server of the site waited too long for another.", [WAIT]],
  505: (h) => [broken(h), "The server does not support this kind of connection.", [OWNER]],
  507: (h) => [broken(h), "The server has no storage left.", [OWNER]],
  508: (h) => [broken(h), "The server went round in a circle.", [OWNER]],
  511: () => ["Sign in to the network", "This network wants you to sign in before you can use it.", ["Open the sign-in page of the Wi-Fi", "Ask who runs the network"]],
};
// Cloudflare stands in front of many sites and has codes of its own.
const edge = (h: string): [string, string, string[]] => [broken(h), "The protection service in front of the site could not reach it.", [WAIT, OWNER]];

export function trouble(error: LoadError, host: string): Trouble {
  const n = error.startsWith("http_") ? +error.slice(5) : 0;
  if (!n) return (NET[error] ?? NET.failed)(host);
  const [title, say, tips] = HTTP[n]?.(host) ?? (n >= 520 && n <= 530 ? edge(host) : n >= 500 ? [broken(host), "The server could not answer this request.", [WAIT]] : ["This page could not be opened", "The site refused this request.", [TYPO]]);
  return { title, say, tips, code: `HTTP ERROR ${n}` };
}
