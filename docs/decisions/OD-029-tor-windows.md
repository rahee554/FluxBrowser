# OD-029 Private windows over Tor

Status: PROPOSED. The owner asked for a plan for later (chat, 2026-12-29). Nothing is built, and no task here starts before the
owner says so. OD-028 is kept for profiles.
Date: 2026-12-29 · Raised by: owner

## Owner request, quoted

- "Can we use the same TOR just like brave is using new TOR Window and it opens a tor window?? can we integrate tor directly in
  our flux browser"
- "if yes plan it for later"

## Answer

Yes. Flux already has most of what it needs: private tabs (InPrivate, OD-027) and a separate browser process and data folder for a
session with a proxy of its own (`Env` in `apps/desktop/src/webviews.rs`). Tor offers a local SOCKS5 proxy, so a Tor window is a
private session whose proxy is a Tor client that Flux starts and stops.

**One thing can stop it: WebRTC.** It can send traffic past the proxy and show the real address. The Chromium switch against this is
ignored by WebView2 (measured on runtime 156, `docs/PRIVACY.md`), and Brave can change its engine while Flux cannot. Flux has only a
page script against it. That is enough for a privacy setting, but not proven for a window that promises Tor. TOR-1 decides this first.

## What the user gets

- "New private window with Tor" in the menu, next to the private one, with a connecting state (percent), and "New identity".
- It never falls back: if Tor is not connected, no page loads.
- `.onion` addresses open there. In a normal tab they are not looked up; Flux offers to open them with Tor.
- Nothing is saved. No extensions, notifications, location, camera or microphone. Agents, the debugging port, request rules, own
  DNS and own proxy do not reach it.
- Tor uses no memory and no disk until it is first used (OD-020). It stops when the last Tor tab closes.
- Honest text on its start page: it hides your address from sites and the sites from your provider, but does not make you look like
  everyone else. The Tor Project recommends against Tor in any browser other than Tor Browser.

## Which Tor

| | A. `tor.exe` as a child process | B. Arti (Tor in Rust) inside Flux |
|---|---|---|
| Source | Tor Expert Bundle, stable 16.0.4 with tor 0.4.9.18 | `arti-client` 0.49.0, MIT or Apache-2.0 |
| If it crashes or is outdated | Flux keeps running | The library may call `exit(1)`, which would end the whole browser |
| Censored networks | Transports are in the bundle | Bridges need a feature, and transports are installed separately |
| Interface | Settled: SOCKS and control port | Not stable before 1.x, by its own documentation |
| Cost | A download on first use, one more process | A larger `flux.exe` for everyone, many new dependencies |

**Recommendation (AI, not approved): A**, downloaded on first use, with the version and SHA-256 fixed in Flux and checked before
every start. Look at Arti again when `arti-client` reaches 1.x, or run it as a separate process.

## Questions for the owner

1. Tor engine: A or B?
2. Where does the download come from: the Tor Project's server, or a copy in Flux's own GitHub release?
3. If TOR-1 finds a leak that cannot be closed: drop the feature (recommended), or ship it without the word "Tor" as a promise of
   anonymity?

## Tasks (`docs/tasks/REGISTRY.md`)

1. **TOR-1 Leak test, go or no-go.** Hand-started `tor.exe`, a session with `socks5://127.0.0.1:<port>`, and a capture of all traffic
   of the WebView2 processes. Look for WebRTC (also in frames made by script), DNS and prefetch, QUIC, and the runtime's own requests.
   Pass: not one packet from that environment goes anywhere but to the Tor port.
2. **TOR-2 Tor process.** Download, check, start, progress, stop; random local port; ends with Flux, also after a crash.
3. **TOR-3 Session.** `Env` gets a Tor kind; closed when Tor is not ready; one port per window, because Chromium cannot sign in to a
   SOCKS proxy, which is how circuits are usually kept apart; `.onion` rules; no HTTPS upgrade for `.onion`.
4. **TOR-4 Flux's own requests.** Site icons, search suggestions, downloads and resending in the interceptor use Tor or are off there.
5. **TOR-5 UI.** Menu, start page, connecting and failed states, mark on the tab, New identity.
6. **TOR-6 Leak test as an automatic test**, run again for each new WebView2 runtime, plus a security review.
7. **TOR-7 Bridges** for networks that block Tor. After the first version.

Keep out: a stored profile over Tor. Its cookies would tie the visits together, which defeats the purpose.

## Name and licence

The Tor marks may not be part of a product name without written permission. Describing what the software uses is allowed with a notice:
"This product is not endorsed or sponsored by, or affiliated with, the Tor Project." The page does not speak about a menu label, so ask
before release. The licence of `tor.exe` was not checked (page not reachable); check it in TOR-2.

## Sources (read 2026-12-29)

- Tor Project on other browsers: https://support.torproject.org/tor-browser/security/using-tor-with-other-browsers/
- Expert Bundle: https://download.torproject.org/tor/ · Trademark: https://www.torproject.org/about/trademark/
- Arti client: https://docs.rs/arti-client/latest/arti_client/
- Chromium proxies (SOCKS5 carries TCP only): https://chromium.googlesource.com/chromium/src/+/HEAD/net/docs/proxy.md (search summary)
- Brave: https://support.brave.app/hc/en-us/articles/360018121491 (search summary; the page itself refused the request)
