# Automatic updates and the portable copy

Code: `apps/desktop/src/update.rs`, `installer/flux.iss`. Decision: [OD-026](decisions/OD-026-updates-and-portable.md).

## Three kinds of copy

| Copy | How Flux knows | Data | Updated by |
|---|---|---|---|
| Installed | `unins000.exe` beside `flux.exe` | `%LOCALAPPDATA%\FluxBrowser` | the new installer, run silently |
| Portable | `portable.txt` beside `flux.exe` | `data` folder beside `flux.exe` | Flux exchanges its own files |
| Source build | neither | `%LOCALAPPDATA%\FluxBrowser` | never |

`FLUX_DATA_DIR` still wins over all of them.

## What happens

1. 15 seconds after the start and then every 6 hours Flux asks
   `https://api.github.com/repos/rahee554/FluxBrowser/releases/latest`. Off: Settings > About > Update automatically.
   "Check now" there works either way. Profiles of tests and agents (`FLUX_AUTOMATION=1`) never ask by themselves.
2. Drafts, pre-releases, and versions that are not higher than this one are ignored.
3. The file is downloaded to `<data>\updates`. Its address is built from our repository, the version and a fixed name, never
   taken from the answer: `FluxBrowserSetup-<v>.exe` or `FluxBrowser-<v>-portable-x64.zip`.
4. Its SHA-256 must be the `digest` GitHub gives for that file. No digest: no update.
5. The main menu gets a dot and "Restart to update". Without it the update is put in place when Flux is closed.
6. The checksum is compared again, then:
   - installed: the installer runs with `/VERYSILENT /WAITPID=<pid>`, and `/RELAUNCH=1` after "Restart now";
   - portable: `flux.exe` and `ui` are renamed, the new ones take their place, and if one step fails all are put back.
     The `data` folder is never touched.

   In both, the version before is only set aside (`*.flux-old`) until the new one is complete, and comes back if a step fails. A Flux that is
   opened meanwhile waits (mutex `FluxBrowserSetup`, portable `FluxBrowserSwap`). If the new version is not there at the next start, Settings > About says so.

Requests use the global proxy of Settings, like other downloads of Flux. Nothing about the user is sent; GitHub sees the IP address and
`Flux-Update/1`.

## Limits

- A power cut in the moment between moving the old and the new `flux.exe` can leave none: run the installer, or unpack the zip, again. Data is safe.
- **Releases are not code-signed (OD-004).** The checksum comes from GitHub too, so it finds damaged files, not a release made by someone
  who took over the GitHub account. Protect that account with two-factor sign-in.
- No return to the version before. Install it by hand if a new one does not start.
- A portable copy that moves to another computer keeps tabs, bookmarks, history, extensions and settings. Sign-ins do not move:
  Windows encrypts cookies for one account on one computer.
- A portable copy registers nothing in Windows, so page notifications appear as WebView2's own pop-up instead of a Windows toast.

## Testing

`FLUX_UPDATE_TEST=http://127.0.0.1:<port>` points a **debug** build at a test server (`/latest`, `/download/v<v>/<file>`). Release builds
do not read it.
