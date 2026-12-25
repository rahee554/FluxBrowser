# Isolation fixtures (manual verification)

1. `cargo run -p flux --bin fixture-server` (serves http://localhost:8787, 127.0.0.1 only), then `cargo run -p flux`.
2. Open `http://localhost:8787/cookie.html` in tab A (session 1, isolated) and set a value.
3. New tab B, mode **isolated** (new session): open the same URL. Expect `(empty)`. Repeat with
   `storage.html`, `idb.html`, and `login.html` (log in as alice in A, bob in B; `/whoami` shows each cookie).
4. New tab C, mode **shared** (or existing session 1): same URL shows A's values.
5. `popup.html`: the popup must open as a new tab in the opener's session (cookie matches A).
6. Temporary session: open a tab with mode temporary, set a cookie, close the tab, open a new temporary tab: empty.
7. `download.html`: file lands in Downloads.
8. clear_session_data on session 1 empties A and C; B keeps its values. delete_session closes its tabs, profile folder is removed
   (immediately, or on next start if locked; see `%LOCALAPPDATA%\FluxBrowser\logs\flux.log`).
