# OD-025 DevTools for everyone, own permission prompt, store button, DNS, user agents, request interceptor

Status: APPROVED (owner, chat, 2026-12-25). Only the owner sets this. Scope limited to the quoted requests.
Date: 2026-12-25 · Raised by: owner · Changes: OD-005 and EXT-3 (store button), OD-017 (docked DevTools)

## Owner requests, quoted

- "dev tools should be stackable on sides like other browsers properly"
- "Add inspect elements in the cotext menu.. consider the same context menu as chrome"
- "Add permission options to access webcam and audio and location same as other chrome etc like until close this site or always for this site etc."
- "Replace Add to CHrome button with Add to FLUX automatically in this properly.. no need to click on the address bar right end do it auto direct"
- "theme extentions not supported if not supported show on extention page and hide that button which says add to chrome etc"
- "Add options for custom dns for public v in settings and also in dev / And OVerall useragent and per tab user agent"
- "Always Apply useragent for a specific url or domain as well so always that opened with that useragent"
- "Add proper Request interveptor"
- "were the owner should be directly pushing no PR needed to created by us other contributors will do"

## What it means (main session's reading)

1. **DevTools.** They are still WebView2's own. Flux places their window at the right, bottom or left, or leaves it alone. Inspect,
   F12 and Ctrl+Shift+I work with Developer Mode off too; every other developer feature stays behind its switch.
2. **Permissions.** Flux asks with its own prompt: until I close this site, always, never. "Until I close" ends when no tab
   shows that site any more. An agent cannot answer the prompt.
3. **Store page.** The rule "a page never gets an injected script that talks to Rust" keeps its purpose. Rust runs one script in an
   isolated world, only on `chromewebstore.google.com`, and waits for its return value; the page gets no bridge and cannot call
   Rust. The script counts only real clicks. The extension id comes from the tab address that Rust knows, not from the page, and the
   review dialog always comes first. Only the store's install button is changed; names, descriptions and reviews are not.
4. **DNS.** A DNS over HTTPS server, written into WebView2's own `Local State` file before it starts. It applies after a restart.
   Agents cannot change it.
5. **User agent.** The strongest wins: tab, site, session, everywhere.
6. **Interceptor.** Under the "Request rules" switch of Developer Mode, one tab at a time, never in private windows. What an agent
   stops goes on by itself after 60 seconds. Agents see secret headers only when they ask for them.
7. **Repository.** The owner pushes to `main`. Contributors open pull requests.

Not decided here: Microsoft Defender SmartScreen is off (task SEC-01 is open).
