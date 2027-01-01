# Memory & app management (both editions)

Goal: free memory aggressively **without losing page state** (scroll, forms, logins, video position
where the site restores it). Builds on the memory saver in docs/EDITIONS.md.

## Tab lifecycle (lightest → heaviest), all reversible
| State | How | State kept | Cost to return |
|---|---|---|---|
| `active` | visible | — | — |
| `background` | hidden | everything | instant |
| `trimmed` | `MemoryUsageTargetLevel=Low` (ICoreWebView2_19) | everything (JS keeps running) | instant |
| `frozen` | `TrySuspend` (ICoreWebView2_3): JS/timers/network paused. Any script that Flux runs in a paused page wakes it, and `IsSuspended` still says true: never ask a paused page anything (measured 2026-12-31). The engine may refuse: the tab is `trimmed` then, and the pause is tried again after 30 s (`PAUSE_AGAIN`). A tab an agent has used loses its focus emulation at the pause (`agent_still`): with it the page goes on at full speed although the engine says it paused (measured 2027-01-01) | everything in memory | ~instant (`Resume`) |
| `idle` (hibernated) | snapshot form fields + scroll (+ `history.state`) via script, screenshot thumbnail, then destroy webview | url, history entry, scroll, form values, session cookies/storage | reload + restore snapshot |
| `discarded` | destroy webview (legacy suspend) | url + session data only | reload |

Rules: never freeze/idle tabs that are playing audio/video, loading, pinned (unless user says),
capturing (dev), have an open download, or are in a WebRTC call. Forms with unsaved input go to
`frozen` at most (never `idle`) unless snapshot succeeded.

## Policies (Settings → Performance → Memory saver)
- **Shared processes** (`share_auto`, on by default; `share_process` = always): `--process-per-site`, decided at each start by `perf::worth_sharing`
  from the tabs used in the last day of use and the memory of the computer (OD-050). While tabs share, hidden ones of the website on screen are
  trimmed after 5 s and paused after 10 s (`SHARED_TIMERS`, not in Custom): a busy hidden tab took the page in front from 32 to 7 frames a second, paused it
  was back at 32 (debug build, 2027-01-01). `--renderer-process-limit` had no effect either. Six Wikipedia tabs of one session on 2026-12-31:
  538 and 589 MB apart, 380 and 364 MB shared (private, in memory; 7 against 2 page processes). The gentler
  `ProcessPerSiteUpToMainFrameThreshold` had no effect (558 against 560 MB). Sessions never share: each is a profile.
- **Habits** (`habits`, on; `habits.rs`, OD-050): in Balanced and Max the tab used last of a website looked at on 4 of the last 7 days is not unloaded
  by time; a website whose tabs were left for 10 minutes three times or more, with at most one return in ten, is unloaded after 10 minutes. With
  something typed in the page the usual time counts. Kept in `app_state` key `habits`.
- **Step aside** (`step_aside`, on; `app/aside.rs`, OD-050): after 8 s with another program's window without a title bar over a whole screen, all tabs
  pause, pinned ones too, and the one in front if Flux is on that screen or minimised. Not: sound, calls, downloads, screen recordings, messaging
  sites, "Stay active", a sleep time of its own, agents at work, split view in front. Flux looks every 0.5 s whether the screen is free. An upload by a page waits meanwhile.
- **Calls**: before every pause by time the page is asked whether a call is connected (`ask_call`); if so, again after 30 s.
- Off / Balanced (trim 15 s, freeze 2 min) / Max (trim 10 s, freeze 60 s) / Custom (own times, idle included).
  Balanced and Max never idle a tab by time, so pages are kept (`model.rs` `timers`, `idle_timer`).
- Per tab (tab menu): **Stay active**, sleep after 5 / 15 / 30 min, 1 h, 3 h, or as set in Settings (`tab_sleep`,
  `app/pagecmd.rs`). Kept in SQLite `app_state` key `tab_sleep`; private tabs are not written.
- Memory pressure: when system available RAM < 15% or app total > user cap (default off), idle
  least-recently-used tabs until under the cap.
- **Messaging sites** (`messengers`, default on; OD-041): a tab whose site may show notifications, or one of the known messaging
  sites (`perf::messengers`), is trimmed at most. Up to 6 of them load 10 s after a start (`wake_messengers`; the ids of
  such tabs are kept in `app_state` key `notifies`, none of private or secret ones). The user's own memory limit still pauses them, after
  all others. A page only answers `Notification.permission`; the answer can do nothing but keep its tab running.
- Per-site "never freeze" list; per-tab "keep awake" toggle (context menu).

## Unloading and on-demand parts (0.3.0, OD-047)
- **Unload by time**: `unload_min` (Settings, Performance: "Unload tabs you have not used for", default 60 min, 0 = never).
  It is the idle timer of Balanced and Max (`model.rs` `idle_timer`); Custom keeps its own times. A pinned tab, a tab that
  plays sound and a messaging tab are kept by the rule in the Settings text (`Settings.svelte:257`); the code path that skips them
  was not checked in this pass. Return: the page loads again at its place. Evidence: `model.rs:785-834`, live run with one minute
  (2026-12-31).
- **Extensions in isolated sessions** (`ext/need.rs`): each session runs its own copies, so they start only when needed.
  `Wakes`: `Everywhere` (blockers, themes), `Logins` (password managers, detected by id in `MANAGERS`), `Sites` (one site),
  `Click` (its button). The setting `Isolated` is `Needed` (default), `Always` or `Click`. Live with Bitwarden: 895 MB in six
  isolated sessions with it, 358 MB while it waits (2026-12-31).
- **Shared processes** above is the same rule: memory only while it helps.

## Extensions for certain websites (OD-048)

An extension kept to certain websites runs only while one of them is open (`docs/EXTENSIONS.md`). Live run 2027-01-01 with two very small
test extensions, private memory of the whole process tree: 175 MB with both running, 151 MB while they rest. Large ones were not measured.

## Behind the secret profile's lock
- Locking stops every tab of the profile except: tabs with "Stay active" (`keep_awake`, `profilecmd.rs:579-590`), and, with
  "Notifications while it is locked", tabs that bring messages. Lock by itself after the chosen time.
- Cost: a tab that stays running keeps the profile's files unencrypted while it runs (ENC-1 says otherwise; see
  docs/decisions/README.md, Doc conflicts). Details: [SECURITY](SECURITY.md#encryption-at-rest-od-030).
- After the PIN, the messaging tabs of the profile load by themselves, about 10 s after the start at the earliest. So they can
  go on behind the next lock. With "Notifications while it is locked" they are kept running even if "Keep messaging sites
  running" is off.
- When the profile locks, media in the tabs that stay is paused and picture-in-picture closes. Memory pressure leaves these tabs
  alone. A crash behind the lock is not announced.
- Known limit: a kept tab in a call may go on using the camera or microphone. After a restart nothing arrives until the PIN was
  entered once, because the files are encrypted.
- Evidence: `app/profilecmd.rs:572-590`, `browser.rs:1890-1907` (`lock_secret_but`), `app/perfcmd.rs:279` (`rest_behind_lock`).

## Back and Forward from memory (0.3.0, OD-043 step 2)
- Setting `keep_page` ("Open pages faster", Settings, Performance; default on). It is read at start and passed to WebView2 as a
  browser argument (`main.rs:569`, `webviews.rs:213`), so it takes effect after a restart.
- One page is kept per tab. Back and Forward then come from memory. The more pages a tab keeps, the more memory it takes; the
  engine default keeps six, which Flux does not use.
- A site cleared with "Clear this site" does not come back from memory (`sitecmd.rs` `drop_cleared`).
- Numbers: [PERFORMANCE](PERFORMANCE.md#030-work-2026-12-31-live-runs-private-bytes-of-the-process-tree).

## Off means off (0.3.0, OD-047 item 7)
A switched-off feature lets go of what it kept:
- Agent control off: agents' compare pictures are dropped.
- Shields off everywhere: no downloads and no building of lists.
- Network panels off: recorded requests and console lines are dropped, and recording stops.
- Page tools off: wishes and pictures are dropped.
- The lock clears the network records, compare pictures and wishes of its tabs.
- Not done: the late `User-Agent` request handler stays registered.
- Tests: `shield.rs` `switched_off_downloads_and_builds_nothing`, `no_list_or_switched_off_holds_no_engine`. Memory numbers
  per feature are not recorded (REGISTRY R33-8).

## Task manager (both editions; Shift+Esc)
Table, refreshed every 2 s, sortable:
- **Rows**: Browser (chrome UI + core), each live tab (title, account, state), extensions (when
  added), GPU process, utility processes, "Freed by memory saver" summary row.
- **Columns**: memory (private working set MB), CPU %, state, network (dev only), PID (dev only).
- Per-tab memory: WebView2 `GetProcessInfos` / `ICoreWebView2_?::GetProcessExtendedInfos`
  (renderer process ↔ frames/webviews) where available; if a renderer is shared by several tabs,
  show the process total with "shared by N tabs" — never invent per-tab numbers.
- **Actions**: Freeze, Idle, Wake, Reload, Close, End process (renderer — tab shows "crashed, reload"),
  "Free memory now" (apply Max policy once), "Clear cache (keep logins)".
- Header: total app memory, system RAM used/total, saver savings estimate (sum of memory of tabs at
  the moment they were idled/discarded — labelled as estimate).

## IPC (append-only additions)
UI → Rust: `{cmd:"tab_lifecycle", ids, action:"trim"|"freeze"|"idle"|"wake"}`,
`{cmd:"keep_awake", id, on}`, `{cmd:"free_memory_now"}`, `{cmd:"end_process", pid}`,
`{cmd:"task_manager", on}` (start/stop 2 s sampling), `set_settings {memory_saver: {mode, trim_s,
freeze_s, idle_s, ram_cap_mb|null, never_freeze: string[]}}`.
Rust → UI: `{type:"processes", sampled_at, system:{total_mb, avail_mb}, rows:[{kind:"browser"|"tab"|"gpu"|"utility"|"extension",
pid, mem_mb, cpu, tab_ids?:string[], title?, state?}], saved_mb_est}`.
`TabState` gains `"trimmed" | "frozen" | "idle"`; `Tab.keep_awake: boolean`; `Tab.thumb?: string` (data URL, idle only).

## UI
- Dot states: trimmed = normal dot; frozen = dot with snow/pause tint (muted ring); idle = hollow dot
  (existing "suspended" look) + thumbnail on hover.
- Tab context menu: Freeze, Idle (free memory), Keep awake ✓. Bulk bar: Freeze / Idle selected.
- Toolbar memory chip (optional, off by default in general): app memory, click → task manager.

## Status (implemented)
- **Idle**: `perfcmd.rs` runs `perf::SNAP_JS` in the hidden page, validates it (`snap_parse`: object, `v:1`, <= 64 KB, `rtc` = 0),
  takes the thumbnail (`CapturePreview` with the view shown far outside the window, because a hidden view never completes the
  capture; scaled to 240 px and JPEG-encoded with WIC), stores `snap:<tab id>` in SQLite `app_state`, then marks the tab `idle`
  (the view is destroyed by the next sync). Waking creates the view; the snapshot is applied on the first finished load of the
  same document (fragment ignored) and deleted. A redirect elsewhere drops it. Not persisted: `Tab.thumb`, `keep_awake`.
  Snapshot failure (script error / over cap) -> the tab is frozen instead; a WebRTC call or any block -> nothing happens
  (retry after 60 s). WebRTC is detected by `perf::INIT_JS` (document-start wrapper counting connected/connecting
  `RTCPeerConnection`s in the top frame; calls inside iframes are not seen). Downloads: `DownloadStarting`/`StateChanged` per tab.
- **Timers**: `idle_s` applies in Custom only (and a tab's own sleep time). Manual freeze/trim stays even with the
  saver off. The hover card of a tab shows the memory of the process that runs it, with the number of tabs sharing it. The older `suspend_after_min` / `max_live_webviews` discard (no snapshot) is unchanged; Dev/Perf presets still use it.
- **Pressure**: `ram_cap_mb` always; the 15% free-RAM rule only when the saver is not Off. Sampled every 10 s (`procs::once`) or
  2 s with the task manager open; LRU eligible tabs are slept until the estimated need is met.
- **Task manager**: `procs.rs` (Toolhelp tree, `PROCESS_MEMORY_COUNTERS_EX2.PrivateWorkingSetSize`, `GetProcessTimes` deltas / cores).
  Browser row = Flux + WebView2 browser process + chrome UI renderer (pid = Flux's, never endable). Renderer -> tab through
  `ICoreWebView2_20::FrameId` matched with `FrameInfo2::FrameId` of `GetProcessExtendedInfos`; shared renderer = one row with all
  `tab_ids`. Extension renderers (`chrome-extension://` frames) are kind `extension`. `end_process` only accepts pids of the last
  sample that are still in Flux's descendant tree and not in a browser row. Automation (dev): `{"cmd":"processes"}` returns
  the last rows. `saved_mb_est` = memory of tabs at the moment they were idled, for tabs idle now (estimate; a shared renderer's
  total is split evenly).
- **Clear cache (keep logins)**: DISK_CACHE + CACHE_STORAGE for every live profile via the profile API, plus cache folders of
  profiles with no live view removed from disk; toast with the freed MB.
- Shift+Esc in a page -> shortcut `task_manager`. UI: idle thumbnail shows on hover in the quick switcher and task manager.
- Tests: unit (`perf`, `procs`, `ipc`), e2e `apps/desktop/tests/e2e_mem.rs`.
