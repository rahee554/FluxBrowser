// DNS servers one can choose without typing, for all tabs (Dns.svelte) or one (tab menu). DNS over HTTPS only.
export const DNS_SERVERS: [string, string, string][] = [
  ["https://cloudflare-dns.com/dns-query", "Cloudflare (1.1.1.1)", "Fast. Cloudflare says it does not sell or use your lookups for ads."],
  ["https://dns.google/dns-query", "Google (8.8.8.8)", "Run by Google."],
  ["https://dns.quad9.net/dns-query", "Quad9 (9.9.9.9)", "Blocks known harmful sites."],
  ["https://dns.adguard-dns.com/dns-query", "AdGuard", "Blocks ads and trackers."],
  ["https://family.cloudflare-dns.com/dns-query", "Cloudflare for Families", "Blocks harmful and adult sites."],
];
export const okServer = (s: string) => /^https:\/\/[^\s/@]+\.[^\s@]+$/i.test(s.trim());
/** Its name, or the host of one that has none. */
export const dnsName = (s: string | null | undefined) => (!s ? "" : DNS_SERVERS.find((k) => k[0] === s)?.[1] ?? s.replace(/^https:\/\//, "").split(/[/?{]/)[0]);
