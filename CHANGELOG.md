# Changelog

All notable changes are documented here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versioning: [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.4] - 2027-01-02

Flux opens PDF and SVG files and shows them in Explorer, extensions get keyboard shortcuts you can choose, and Ctrl+F5 really loads everything again.

### New
- Flux opens PDF and SVG files. Right-click a file, "Open with", Flux Browser; or choose Flux for these files in Windows (Settings, General, "Default browser").
  Explorer then shows the first page or the drawing with a small Flux mark in the corner. An SVG with texts or style sheets, and a PDF with a password, show an
  icon instead. Websites and AI agents get to none of your files. For the installed Flux, not the portable one.
- A dot on the main menu (three dots) when Flux needs a restart. The first entry of the menu is then "Restart now", or "Update now" when a new version is ready.
- Keyboard shortcuts of extensions: Settings, Extensions shows them, and you can choose or remove their keys. "Configure" in Claude in Chrome opens it, and the
  extension knows its keys; before, a message said "Blocked popup with unsupported address".
- A Downloads page with a search, in a tab of its own: Ctrl+J, the main menu, or "Show all downloads" in the downloads panel.
- A Sessions page in the main menu: your normal tabs, every profile, isolated website and private tab, each with its open tabs. Click a tab to go to it.
  A locked profile shows only that it is locked.
- DevTools (F12) have a device button for phone and tablet sizes. It was only in the toolbar, where it is hidden at first since 0.3.3.
- Settings, Extensions: a profile that got an extension's sign-in from Main shows "Revoke". It deletes what the extension saved there; Main keeps its sign-in.
  A copy made with an earlier version shows it after you copy once more.

### Changed
- The accent colours Blue, Violet, Pink, Red and Green are fresher, and the Flux icon in them is much easier to see on a dark taskbar. Blue is a sky blue now.
  The orange icon keeps its colours. Teal and Amber are gone from the list; whoever uses one of them keeps it as a colour of their own.
- Extensions start in a profile only when they are needed, as they already did in isolated tabs: a password manager when a page asks you to sign in, or when
  you click its button. Until then they use no memory there. "In profiles and isolated tabs" has the other choices.
- "Copy from Main" is shown only where the extension is switched on.
- "Notifications while it is locked" is now called "Keep messages running while it is locked", and says that WhatsApp, Snapchat and other messaging tabs
  load again after the PIN without it.
- Pages and files from your own computer (localhost, 127.0.0.1) are never taken from the cache, so you always see your latest files. Websites keep their cache.

### Fixed
- The arrow in the Flux icon is whole: its tip was cut off at the bottom.
- Ctrl+F5 loads everything of the page again, also what the page asks for after it has loaded. Only that page: the next one uses the cache as usual.
- A small file that was downloaded at once no longer shows "0 B".
- Animations "On" in Settings, Appearance counts for websites and the new tab page too when Windows is set to show none (after a restart of Flux).
- Tabs open and close with their animation again.

## [0.3.3] - 2027-01-01

Claude in Chrome works in Flux, Flux can be your default browser, and a freeze after the start is gone.

### New
- Flux can be your default browser: Settings, General, "Default browser" opens the place in Windows where you choose it. Links in other programs
  then open in a normal tab. For the installed Flux, not the portable one.
- Reload an extension without restarting Flux: right-click its icon, or the button in Settings, Extensions. It keeps its settings and sign-in. A password manager
  may ask for its master password again.

### Changed
- Messages appear at the bottom right. Settings, Appearance, Messages has the other places.
- The toolbar has fewer buttons: Split view, Device mode and Developer dock are hidden at first. Switch them on in Settings, Appearance, Buttons. They stay in the
  main menu and on their shortcuts.

### Fixed
- Claude in Chrome can work in Flux: it gets the window and tabs it asks for, and can click and take pictures in tabs behind the one you look at.
  Before, it ended with "Blocked popup with unsupported address". Other extensions that open an empty tab or window work too.
- Flux could stop answering a few seconds after the start, for example after an update: the window was there, but no click did anything.
- Settings, Appearance: the two colours for a background of your own and their buttons stood on top of each other. They are in one row again.

## [0.3.2] - 2027-01-01

Links open beside their page, Flux steps aside for games, and tabs take less memory where it does not slow you down.

### New
- Copy an extension from Main: its sign-in and settings go into another profile or session, so you set it up only once. Switch it on in
  Settings, Extensions, "Copy from Main". Then right-click the extension in that profile, or open "Where it works". A password manager
  may still ask for its master password.
- Flux steps aside while a game or another program fills the screen: its tabs pause, so the program gets the computer. Sound, calls, downloads,
  screen recordings and messaging sites go on, and your page is back in about half a second. Settings, Performance.
- Flux learns which sites you come back to. A site you use on most days stays loaded, a site you never come back to is unloaded after 10 minutes.
  This stays on your computer, leaves out private tabs, and goes away when you clear the history. Settings, Performance.

### Changed
- "Share memory between tabs of one website" is now Automatic: Flux shares when it saves enough, decided at each start, and pauses the hidden tabs
  of that site sooner so that they do not slow down the one you see. Always and Never are there too.

### Fixed
- A link that opens in a new tab opens beside the tab you clicked it in, not at the end. Several links from one page stand in the order you clicked them.
- A call without sound in a background tab, and a page that records the screen, were paused after two minutes. They now go on.
- A page that the ad blocker stops, such as apps.admob.com, showed an error page of Microsoft Edge. Flux now shows its own page, says that
  the ad blocker stopped it, and has a button "Open anyway". Sites that answer with an error and no page get a page of Flux too,
  with a message for each error code.
- A site that your network blocks, such as with an ad blocker in the router, was shown as "not found". Flux now says that the network blocks it.
- Switching the ad blocker off for a site in a private tab is no longer written to disk. It lasts until Flux closes.

## [0.3.1] - 2027-01-01

Private tabs keep their pictures to themselves, a tab can change its session, and an extension can be kept to a few websites.

### New
- Pictures of private tabs are hidden in Ctrl+Tab, on the card that shows when you point at a tab, and in lists. The secret profile
  counts as private. Choose hide, blur or show in Settings, Appearance, "Pictures of private tabs". For one tab: right-click it,
  "Picture in previews". That works for normal tabs too, and is kept when you close and reopen the tab.
- "Convert tab to" in the tab menu makes a tab normal, private or isolated, or moves it to another isolated session or profile. The
  page loads again there and takes no sign-in along. The tab keeps its name, and within the same list of tabs also its place, group and split. Tabs of the secret profile stay in
  it: use "Bring to the main tabs" to see them there.
- Keep an extension to certain websites: right-click it, "Works on", or open Settings, Extensions, "Where it works". It runs only while
  one of these websites is open, stops two minutes after the last one is closed, and gives its memory back. Its settings and data stay.
- Choose for every extension which profiles and sessions it works in, also without isolated tabs.
- While you hold Ctrl+Tab, a small mark on the tab strip shows which tab is chosen.

### Changed
- Ctrl+Tab goes through your tabs in the order of the tab strip: the next tab to the right each time. This also applies after an update
  from an older version. For the earlier order, choose "Last used first" in Settings, Appearance, "Ctrl+Tab".
- The pictures for Ctrl+Tab are no longer written to a temporary file on their way.

### Fixed
- A tab that the engine did not pause was shown as paused, and went on running. Flux notices it now and tries again after 30 seconds.
- A tab that an AI agent had used went on running at full speed while it was shown as paused.

## [0.3.0] - 2026-12-31

Pages side by side, message dots for every profile, less memory for tabs you do not use, and Back at once.

### New
- Split view: up to six pages side by side. Drag a tab onto the side of a page to put it beside it, or onto its middle to show it in
  that place. Twelve ready layouts are behind a button in the toolbar. "Show side by side" is in the tab menu, "Open link in split view"
  in the menu of a link. Alt+Shift+N shows two tabs side by side, and ends it again. Alt+Shift+Left and Right move between the pages. The split comes back after a restart.
  Tabs of the secret profile are never put in a split with other tabs, and a private tab is gone from its split after a restart. Pin, group and move work on the whole split.
  Cutting out part of a page is not in this version.
- Clear one site: "Clear this site…" in the address bar clears the history, the stored data and the permissions of one website, in one
  session only. Your other sessions keep their sign-ins.
- The address bar lists the isolated sessions of a website, and opens them.
- Tabs you have not used for an hour are unloaded by default. Their page loads again at the same place when you open the tab. Pinned
  tabs, tabs that play sound and messaging sites stay. You can choose another time, or never, in Settings, Performance: "Unload tabs
  you have not used for".
- Extensions in isolated sessions start only when they are needed. A password manager starts on a sign-in page, an extension for one
  site with that site, and the others when you press their button. An update keeps what you chose for each extension.
- Message dots: a red dot on a profile picture means something new waits in one of its tabs, and a tab with news has a dot too.
  Messaging sites that show a count in the title, such as "(3) WhatsApp", get the dot as well. The dot goes when you open the tab.
  Main and every profile now sit side by side in the toolbar.
- Choose for each profile when its picture is in the toolbar: always, only with new messages, or never. Right-click the picture, or open
  Settings, Profiles, "Pictures in the toolbar". While you are in a profile, its own picture is always there.
- Move tabs to Main: drag one tab, or several selected with Ctrl or Shift+click, onto the Main picture. Drag them back onto their
  profile to send them home. The right-click item "Bring to the main tabs" still works.
- Back and Forward open at once on most sites, because each tab keeps one earlier page in memory. It uses about 30 MB for each tab you
  browse in. Switch: Settings, Performance, "Open pages faster". It is on by default, and a change takes effect after a restart.
- The debugging port opens for one run only. Turn on "Open it at every start" in Settings, Developer Mode to keep it.
- Secret profile: while it is locked, everything stops, except tabs set to "Stay active" and, if you turn on "Notifications while it is
  locked", tabs that bring messages. Those keep running in the background, and after the PIN the messaging tabs load by themselves,
  so they can go on behind the next lock. Their media is paused while locked, and picture-in-picture closes. While such a tab runs,
  the files of the profile are not encrypted. A kept tab in a call may go on using the camera or microphone. After a restart
  nothing arrives until you enter the PIN once.
- "Share memory between tabs of one website" in Settings, Performance: several tabs of one site use less memory together. It is off by
  default and takes effect after a restart.

### Changed
- Less disk writing and less redrawing while you browse. The blocker keeps the rules of each page.
- Turning a feature off frees the memory it used. Network records and console lines go, and recording stops. Page tools drop their
  pictures and wishes. Agent control drops its comparison pictures. Shields off: no downloads and no building of lists.
  Locking the secret profile clears the records and pictures of its tabs.

### Fixed
- "Restart now" and closing Flux no longer show "not responding" on a busy computer. The window goes away at once, the pages close out of
  sight, and an engine that does not answer is ended after 15 seconds. Your tabs are saved before that.
- Settings opens again where you left it: the same section, search and place on the page, after a visit to another tab.
- An extension update in isolated tabs no longer resets where it was started or what you chose. A page it reloads keeps what was
  typed there; if the page answered a sent form, a message asks you to reload it yourself.

## [0.2.9] - 2026-12-31

Messaging sites get messages in the background, and Flux asks which account to sign in with.

### New
- Sign in with Google, Microsoft, Apple, Facebook or GitHub: when an isolated tab has an account there too, Flux asks which session you
  want. Choose one, and the website opens in it. You can turn the question off in Settings, General.
- WhatsApp, Snapchat, Telegram and other sites that you let send notifications keep running in the background, so messages arrive without
  a visit. After a start they load by themselves. The tab has to stay open. Switch: Settings, Performance.
- E-mail and phone links have their own place in Settings, Privacy and security: the app of Windows, Gmail, Outlook, Yahoo, another
  website, or nothing.
- Settings lists everything a site may ask for, with a switch for each: camera, microphone, location, notifications, clipboard, downloads,
  files, screens, fonts, MIDI, motion sensors and sound that starts by itself.
- A link in an isolated tab opens beside it, in a group with the name of its website. Right click on a link: "Open link in new tab
  (Main)".

### Changed
- Files of websites are no longer deleted after 30 minutes, so a site you visit again loads faster. The limit is 1 GB now. If you had
  chosen another setting, it stays.

### Fixed
- The box "wants to open email links", which stood apart from its button and could not be moved, is gone. All questions of websites look
  the same now.
- With all filter lists turned off, the blocker went on blocking until the next start.
- Flux needs less memory while blocking is off, and measures less while its window is minimised.

## [0.2.8] - 2026-12-31

Windows of extensions show their page, and a new tab is a normal tab.

### Changed
- Every new tab is a normal tab, in Developer Mode too. Only Ctrl+click on the New tab button, or its menu, opens an isolated one.
- An isolated tab belongs to a website and is named after it, for example "github.com", and "github.com 2" for a second account. The numbers
  (Session 4, Session 5) are gone, and a normal tab has no label in the toolbar any more.
- The menu of the New tab button lists your isolated websites, in Developer Mode the sidebar too. Click one to open it again, signed in as
  before.
- An isolated tab that you close before you open a website leaves nothing behind.

### Fixed
- The window that Bitwarden opens for a passkey was white. The same could happen to every extension that sets the size of its window.
- Flux could close by itself at the moment an extension opened a window.
- Icons of websites show earlier, while the page still loads, and also on local and `http://` pages.

## [0.2.7] - 2026-12-31

Side panels, so that Claude and other extensions that live beside the page work.

### New
- Extensions can open their side panel. Press the button of the extension, for example Claude: the panel opens beside the page, and you can
  drag its edge to make it wider. The button, or the cross, closes it. A panel for one tab goes and comes back with that tab.
- Extensions can put tabs in groups. The groups work for the extension itself; the tab bar does not show them.
- The keyboard shortcuts that extensions suggest work, for example Ctrl+E for Claude. Flux keeps its own shortcuts. Ctrl+K still searches
  when an extension has Ctrl+E.

### Changed
- The Flux logo on a new tab builds itself more smoothly: its bands sweep in one after the other, the cursor lands, the name follows.
- What Settings says may not work in your extensions is brought up to date.

### Fixed
- Extensions with a large icon show it, not only their first letter.
- An extension that you use on a new tab is no longer told about the page you were on before.

## [0.2.6] - 2026-12-30

Isolated tabs for everyone, and extensions that keep their windows and their data.

### New
- Isolated tabs work without Developer Mode. Switch them on in Settings, General, then hold Ctrl and click the New tab button. An
  isolated tab has its own cookies and sign-ins, so you can use one site with several accounts. Other new tabs stay as they are.
- Isolated tabs are easy to tell apart: a ring in the colour of their session on the tab, on the new tab page and in the toolbar.
- Put a colour behind the icon of a tab when the icon is too dark or too light to see. Right-click the tab, Icon background.

### Changed
- The secret profile unlocks as soon as you enter the right PIN. Its pages follow once their files are decrypted, which is also faster.
- In the list of extensions the pin is at the right, and the bin shows when you point at a row. Turning an extension off is in its
  right-click menu and in Settings.
- Flux no longer looks for data from before 0.2.5 under an earlier name. If you still have 0.1.0 or 0.2.0, install 0.2.5 first and start it
  once: that keeps your tabs and sign-ins.

### Fixed
- The window of an extension stays open while you choose a file, or while another program is in front.
- Extensions can open small windows of their own, as in Chrome, for example to unlock a password manager. Before, they opened as a tab.
- An update of an extension keeps its settings and its sign-in. Until now they were lost.
- The pictures and titles of the Ctrl+Tab window no longer lie on top of each other.
- After Ctrl+Shift+L you can type the PIN at once.
- Unlocking again right after locking no longer waits until all files are encrypted.
- With Developer Mode off, a new tab always opens among your normal sign-ins, also when an isolated or a private tab is in front.
- With Liquid glass, the coloured dot on the icon of a tab no longer has an outline.

## [0.2.5] - 2026-12-30

Extensions that open as they should, DevTools inside the window, an API client, and a quick way between tabs.

### New
- Hold Ctrl and press Tab to see your tabs as pictures, the last used first. Let go of Ctrl to open the chosen one, or click it.
  Settings can keep the order of the tab bar instead, or turn the pictures off.
- Ctrl+Shift+U switches the profile.
- The dark theme has three depths: grey, dark and black. Settings, Appearance.
- JSON opens as a tree you can fold, search and copy from, with the same data as a table beside it. Click a cell to copy it, or change
  cells and copy the result. The original text is one click away. (Developer Mode)
- API client in the developer dock: write a request with its address, headers, sign-in and body, send it and read the answer.
  Save requests, use variables, add checks, and paste or copy a request as cURL. (Developer Mode)
- Requests in the developer dock: everything a page asks for, with filters. Choose some of them, or all, and save them as HAR, JSON, a
  table or cURL. Private tabs and the secret profile cannot be saved this way. (Developer Mode)
- You can put single developer tools into the main bar. (Developer Mode)
- The menu of the new tab button opens a new isolated tab. (Developer Mode)

### Changed
- DevTools stay in the Flux window, at the right, bottom or left. Their edge is easier to take hold of. If you choose a window of their
  own, a message offers the way back.
- The interceptor is a tool of Developer Mode. It says clearly when a page waits for you, and can also only watch.
- The logo inside Flux follows your accent colour, and the accent is blue to begin with. Main has the same colour until you choose one.
- The button for an isolated tab beside the new tab button is off to begin with. Settings brings it back.
- Glass is calmer and easier to read.
- When you drag a tab, the others glide to their new place.
- The browsers in the user agent list are the ones of today. Chrome and Edge follow the engine. With Developer Mode and automatic
  updates on, Flux asks Mozilla once a week which Firefox is the latest.
- Flux keeps its data in `%LOCALAPPDATA%\FluxBrowser`. If yours is still in the folder of an earlier version, Flux moves it at the
  first start. Your tabs, sign-ins and extensions stay.

### Fixed
- The window of an extension, such as Bitwarden, opens in its full size on every page: a website, a new tab, Settings and an isolated tab.
  It knows the page in front. An extension that has only a button and no window works too.
- A tab of the secret profile in Main stopped loading when you went to another tab. It now goes on.
- With the interceptor on, a chat page could seem broken, because its request waited and nothing said so.
- Saving the sessions of closed accounts made tabs appear and go in the tab bar.
- A notification that a website sends without sound made a sound all the same.
- On a very busy computer, Flux could fail to open when it was started again right after closing.

### Security
- With a DNS server of your own, the API client sends a request only through your proxy, to this computer or to an IP address. It never
  asks another DNS server without telling you.
- Requests saved to a file leave out cookies and keys unless you ask for them.
- Flux's own downloads (updates, extensions, blocking lists) can use encryption made to resist quantum computers, where the server offers it.
- Built with Rust 1.101 and the present versions of the parts Flux is made of.

## [0.2.0] - 2026-12-30

Profiles, a password manager, encrypted data, and new tools for people who build with AI agents.

### New
- Profiles: work, home and more, each with its own cookies, sign-ins, user agent, colour and picture. A tab of a profile can be
  brought to Main and keeps its own sign-ins there. Manage profiles opens in a window over the page.
- A secret profile with a PIN or password. While it is locked its folder is encrypted and its tabs show only "Locked tab",
  also after a restart and also in Main. It can lock itself after a while, have a fixed user agent, and its notifications can
  be on or off while it is locked. A forgotten PIN cannot be reset.
- Passwords: Flux asks to save one after you sign in, and offers the saved names when you click into a login field. It fills in only
  after your click. Each profile has its own, and those of the secret profile open only with its PIN. Import from and export to other
  browsers (CSV), and a suggestion for a new password. Main menu, Passwords.
- "Show icon only" in the menu of a tab.
- Main has a colour of its own like every profile, orange to begin with.
- A tab can have a DNS server of its own: right-click the tab, DNS server. It opens with its own cookies and sign-ins, because
  a DNS server belongs to a whole browser process. A small mark on the tab shows it. (Developer Mode)
- A tab with its own user agent shows a mark to the left of the close button. Click it, or right-click the tab, to change or
  clear the user agent.
- The interceptor keeps a list of the requests that went through. Look at one, send it again with changes and read the answer,
  or make a lasting rule of it.
- Request rules can change the headers of an answer, and a redirect can keep the rest of the address, so a whole site can be
  tried against your own server. Ready-made rules for CORS, content security policy, caching, errors and slow answers.
- The cookie tools import and export cookies as JSON or `cookies.txt`, and copy the list as JSON.
- Page tools in the developer dock: keep scripts and run them in the page, check a page (speed, access, errors) and show where a
  problem is, start a site afresh without its data, and see which programs on this computer run a web server. (Developer Mode)
- AI agents can run a whole test written in JavaScript in one call (`run_script`). A failure comes back with its line, the errors of
  the page and a picture. Scripts that never end are stopped. Agents cannot read a page with a password you filled in.
  In our small test an agent was about three times as fast as with Playwright's MCP server, step by step (docs/MCP.md, Speed).
- Settings can restart Flux for a change that needs it, such as the debugging port.

### New for people who build with AI agents (Developer Mode)
- Point and ask: click a part of a page and write what you want. A connected agent gets the element, its styles, a picture and,
  in a development build, the source file. Its answer comes back to you.
- What happened: record a tab, and see its last 30 seconds in order: clicks, loads, errors, failed requests and small pictures.
  Agents can read it too. Never in private tabs or the secret profile.
- Before and after: remember a page, change it, and see what looks different, with new errors, failed requests and speed.
- What makes it slow: a short list of what holds a page up, and what to do about it.
- Save points: keep the cookies and storage of a site as they are now, and go back to them as often as you like.
- Agents: who is connected, in which tabs, and what each one did. Pause one, or bring its hidden tab into view.
- Agent rules: ask me first before an agent pays, sends, deletes or runs scripts; only these sites; and whether agents may use your
  sign-ins. You can open single sessions to them for a test. "Ask me first" goes by the words on a button, so it can miss one.
  With "only these sites", a tab an agent works in does not go to another site; the address you type yourself always works.
- Flux runs without a window: `flux.exe --headless`, or `flux.exe --mcp --headless` for an agent. If Flux is open already, the
  agent's tabs stay out of your tab bar.
- An agent can work signed in as you with `session: "main"`, when you ask it to.
- A tab an agent works in shows a small agent icon, with the agent's name when you point at it.

### Changed
- Addresses, titles, history, bookmarks and settings in Flux's own database are encrypted, with a key that Windows keeps for your
  account. **Version 0.1 cannot open the database after 0.2 has started once.** The portable copy stays as it was, because it
  moves between computers. Files that websites keep on the disk are as in Edge and Chrome: cookies encrypted, the rest not.
- Messages are glass, come and go smoothly, stay for a shorter time, and appear on the side you choose.
- A new logo: a globe whose bands make an F, with a cursor, in orange. The app, its icons, the installer and the website use it.
- "Agent Control" is now called "AI Agent Control".
- A private tab shows the icon of its site at the left and the private icon before the close button.
- Animations has three choices: as Windows, on, and off.

### Faster
- Agents wait less: opening a page and waiting for it took an agent about 85 instead of 245 ms in our test on a local page.
- Flux rests while an agent works in it. The small pulse in the bar kept the graphics card busy all the time; it now stops after a
  few beats.
- The window appears a little sooner after the start.

### Fixed
- Private tabs use the private mode of the engine: nothing of them is written to disk. Sites can now tell that the tab is
  private, as in other browsers. Extensions do not run in private tabs; ad and tracker blocking does.
- Moving backgrounds stood still when Windows was set to show no animations, and when the keyboard was in the page.
- DevTools opened as a window for a moment before they moved to the side. They now open in their place.
- DevTools in a window of their own could open behind Flux.
- "Add rule" in the request rules did nothing.
- "Try again" on a page that could not be opened showed Edge's own error page for a moment. The page of Flux now stays until the
  site answers, and the button says "Trying…" for as long as it takes.
- The icon of "Reopen closed tab" looked like a broken circle. It is now a clear arrow back.
- Settings no longer change their width when you go from one page to another.
- A right-click opened no menu on the new tab page, in Settings and beside an open menu.
- On a computer with a slow disk the window could stay without tabs and buttons after a start.
- "Put to sleep" did nothing for a tab that an AI agent had used in the last five minutes.
- Pages could call a message function of the engine that led nowhere. It is switched off now.

## [0.1.0] - 2026-12-25

The first version.

### The browser
- Tabs with groups, pinning, search and private tabs. Tabs you leave alone are paused to save memory and come back where you
  left them. Everything returns after a restart.
- Ad and tracker blocking built in, with a switch for each site.
- Extensions from the Chrome Web Store, or from a `.crx` or `.zip` file, after you have seen what they ask for.
- Bookmarks, history, downloads with progress, find, zoom per site, print, full screen, site permissions, notifications and a
  task manager.
- A liquid glass look (Windows 11 22H2 or later), light and dark themes, accent colours and a new tab page of your own.
- The right-click menu of a page has what Chrome and Edge have: open links and pictures in tabs, save, copy, print, search for
  the selected text, page source (Ctrl+U), and Inspect.
- DevTools at the right, bottom or left of the page, or in a window of their own. The picker shows an element on hover and opens it on click.
- A site that wants your camera, microphone, location or notifications asks: until you close the site, always, or never.
- "Add to Flux" is a button on the Chrome Web Store page itself. Themes say there that they do not work in Flux.
- Turn an extension on or off, pin it or remove it from the extensions button.
- Tabs: a picture and the memory use on hover, Ctrl+G to group, tabs that make room while you drag, and a choice of when a tab goes to sleep.
- Zoom in the address bar. The page source opens as `view-source:`.
- Choose a DNS server; lookups to it are encrypted.
- Choose the user agent for every tab, for one site or for one tab, from a list or your own.
- Settings, Appearance, Window: corners, height of the bar, size of tabs, animations, and which buttons are shown.
- Moving backgrounds for the new tab page that follow the pointer. They stop while the page is not visible.
- A small game on the page you see without a connection.
- A clearer sidebar, with numbers and colours for sessions.
- Shift+click selects a row of tabs, Ctrl+click adds one, in the tab strip and in the sidebar. A tab's menu can take it out of its group or ungroup them all.
- Close tabs one after another without moving the pointer: the tabs keep their width until a second after the last click.
- An installer, and a portable zip that keeps everything in a `data` folder beside the program.
- Automatic updates from GitHub. They are put in place when you close Flux, or at once from the main menu. Settings, About turns them off.
- The window opens in its own colour and glass, and the interface settles into it. With reduced motion it appears at once.
  A maximised window opens at full size, without a smaller one first, and a window no longer grows by a pixel with every start.
- With glass on, the bars and menus have a tint and an edge of their own, so they stay readable over a white desktop or page.
- The saved zoom of a site applies as soon as its page appears. Before, a page could show at the zoom of the last site until it had loaded.

### Developer Mode (off by default)
- Device mode, request rules, a request interceptor (stop, read, change, answer or drop a request), network conditions, cookie tools, isolated sessions, user agent per tab, proxy per
  session, unpacked extensions and a debugging port for Playwright and Puppeteer scripts. Each has its own switch.
- Agent control: an MCP server with 80 tools inside the browser, a lock on the tab an agent uses, take over at any time, runs
  without a window, temporary browsers and ready-made scripts.

### New name
- The browser is called Flux. The program is now `flux.exe`, its variables start with `FLUX_`, and its data folder is `%LOCALAPPDATA%\FluxBrowser`. A profile from before stays in use where it is.

### Known limits
- Windows 10 and 11, 64-bit only. Not code-signed.
- Some extensions work only partly. Extension themes are not supported.
- Clicking a Windows notification is not yet confirmed to open the site in every case.

## Development notes before 0.1.0

Added (2026-12-25, UI-4):
- Liquid glass look (Settings, Appearance; on by default, Windows 11 22H2 or later). Menus and messages over a page have smooth corners.

Changed (2026-12-25, OD-021, implementation in progress):
- One browser. The separate `flux-dev` build, the `dev` Cargo feature, `ui/dist-dev` and `FluxDevSetup` are removed.
  Developer Mode is a Settings switch. Each developer feature has its own switch; agent control (automation API) is one.
- MCP server runs as `flux.exe --mcp`.
- `FLUX_AUTOMATION=1` works only with `FLUX_DATA_DIR` set to another folder.
- Settings keys `automation` and `dev_features` are ignored. Old settings files still load.

Verification (2026-12-25, main session, real app and tests):
- Live: Settings opens in about 40-60 ms; 40 tabs opened and switched (average 30 ms, no reloads); a killed page process
  reloads itself; Dark Reader and uBlock Origin Lite installed from the store with progress; Dark Reader popup names the
  site; Picture-in-Picture toolbar click delivered; file download with progress; element fullscreen in and out; error pages
  for an unknown host and a refused connection, cleared on retry; site permission set and list; notification shown.
- Not verified live: clicking a Windows notification (desktop was locked); native messaging.
- Tests: general 159 passed; dev 169 passed; flux-mcp 9 passed. `clippy -D warnings` clean for both builds.

### Added (Developer Mode)
- A tab an agent controls shows a lock and takes no input from you. "Take over" in the address bar stops the agent there.
- Agents can work without a window (`--headless`) and in a temporary browser of their own (`--isolated`).
- Built-in scripts for agents: sign in, search, fill by label, cookie banners, tables, links, articles, page check, pictures
  at several sizes. Agents can save and record their own.
- New agent tools: storage, highlight, make_locator, drop, record. Background tabs, window size, JPEG pictures, search in a
  snapshot, contrast and forced colours.
- Debugging port: your own Playwright and Puppeteer scripts can connect. A switch of its own, off by default, applied at
  start. Flux's interface runs in a separate process that the port cannot reach (OD-022).

### Changed (Developer Mode)
- Agent tools refuse arguments they do not know, and name the ones they take.
- "Separate accounts" is now "Isolated sessions". The Dev panel shows the session of the tab, opens a new isolated tab, and
  opens the current page again in a session of its own.
- Agent control: a snapshot ref is refused after the page was replaced; typing continues at the end of a field; a dialog or a
  page that did not load is reported at once.

### Security (agent control)
- Agents cannot change developer settings in any request shape, approve an extension, send Flux's own files or network
  paths to a site, or save pages of private tabs to disk. "Leave site?" is only answered while an agent is at work.
- Text from pages is marked as untrusted in every tool that returns it.

### Fixed
- Importing a session, and cookie tools for a session without an open page, work again.
- The end of a page that was already replaced no longer brings back its address or stops the loading sign.
- "Memory in use" (Settings and the toolbar chip) counts every Flux process; before, it left out the web pages.
- Two downloads with the same name at the same time no longer share a file; a download cut off by a page crash is shown
  as stopped.
- The address bar follows the tab when you switch tabs.

### Removed
- Developer dock Network and Console panels (OD-017). Use WebView2's own DevTools: F12, or "Open DevTools" in the dock.

### Changed
- Extensions: MV3 installs get a worker wrapper (`ext/worker.rs`). `tabs.query` and `windows.*` answer like a one-window browser,
  and a toolbar click reaches `action.onClicked`. Unpacked extensions are not changed.
- Silent extension updates need: both versions from the store, a newer version, and no new permission or host.
- Extension package and filter-list downloads use the global proxy, HTTPS only. A SOCKS proxy stops the download.
- `ext_load_unpacked` is refused unless Developer Mode is on.

### Added
- Start page: wallpapers, gradients, solid colours, own picture, clock, bookmarks, most visited, recently closed.
- Accent colours. Offline and connection error pages with retry. Downloads button with progress.
- Site permissions list in Settings (WebView2's saved choices).
- Extensions installed as MV3 can open their own pages (welcome, options) as tabs; websites cannot open them.
- Alt+Enter in the address bar opens the typed address in a new tab.
- Website notifications as Windows toasts; a click opens or focuses the site's tab.
- Tab open and close animation, off with reduced motion.
- Two editions from one codebase: general Flux and Flux Dev (`--features dev`, binary `flux-dev`, own data root, title, UI
  dir `ui/dist-dev`, icon and installer `FluxDevSetup`). Developer features are compiled out of the general build, including the
  automation API, DevTools (F12 / Ctrl+Shift+I do nothing), emulation, per-session UA/proxy, cookie file IO and the dev IPC commands.
- Smart cache cleaning: `--disk-cache-size`, a 10 minute trim of cached files older than `keep_minutes` per live profile (never
  cookies, storage, IndexedDB, service workers, passwords), optional CacheStorage trim, `metrics.cache_mb` / `cache_freed_mb`.
  Test: `e2e_cache`.
- Memory saver: background tabs are trimmed (memory target Low) then frozen (TrySuspend) per mode (off/balanced/max/custom);
  tab states `trimmed` and `frozen`; old `{enabled, level}` settings migrate.
- Idle with snapshot: a hidden tab is put to sleep after `idle_s` (or on demand / RAM pressure): scroll (window + scroll
  containers), changed form fields (never password, file, `autocomplete=off`), `history.state` are captured by script (<= 64 KB,
  stored in SQLite), a ~240 px JPEG thumbnail is taken, the WebView is destroyed (`idle`). Waking reloads the URL and restores the
  snapshot after load (input/change events dispatched). Never for audio, loading, pinned, keep-awake, never-freeze hosts, open
  downloads, live WebRTC calls or (dev) capture; if the snapshot fails the tab is frozen instead.
- RAM pressure: `ram_cap_mb` (process-tree private working set) or system RAM under 15% free puts least recently used eligible
  tabs to sleep (at most every 10 s).
- Task manager (Shift+Esc): 2 s sampling of Flux's process tree (private working set, CPU %), renderer -> tab mapping through
  WebView2 `GetProcessExtendedInfos` + main frame ids, shared renderers listed once, saved-memory estimate; IPC `task_manager`,
  `tab_lifecycle`, `keep_awake`, `free_memory_now`, `end_process` (only our own tree, never the browser/UI processes),
  `clear_cache_keep_logins`. `suspend_tabs` is now an alias of idle. Test: `e2e_mem`.
- `scripts/build-release.ps1 -Edition general|dev|both`; CI builds and tests both editions.
- Native page-focused shortcuts (new_temp, new_same, duplicate, pin, focus_search, toggle_sidebar, cycle_focus, move_left/right,
  new_group, shortcuts, toggle_device, settings, toggle_dock) forwarded to the UI and swallowed from the page.
- `tab_patch` IPC deltas for title/url/loading/favicon/nav events (UI opts in with `ready.patches`); startup timeline in the log.
- Shields: first requests wait (max 2 s) for the cached engine to load, so nothing slips through unfiltered at launch.
- Benchmark: `BENCH_TAG` result suffix; skipped (not failed) in debug builds. Hashed UI assets served with immutable caching.
- Isolated, shared, and temporary sessions, each backed by its own WebView2 profile; cookies, localStorage,
  and IndexedDB isolation verified by an end-to-end test, including after restart.
- Frameless window with a single top bar; tab display modes (normal, compact, dots).
- Sidebar with workspaces, groups, sessions, tabs, and recently closed tabs.
- Settings modal; light and dark themes.
- Tab restore after restart (SQLite metadata store, WAL, versioned migrations).
- Strict IPC layer between the Svelte chrome and Rust (origin check, `deny_unknown_fields`).
- Page screenshots via WebView2.
- Local automation API (127.0.0.1, per-run token, audit log; off by default).
- `flux-mcp` MCP server (stdio, 51 tools).
- Open-source project files: licenses (MIT OR Apache-2.0), contributing guide, code of conduct, security
  policy, issue/PR templates, CI, roadmap.
- UI banner shown when the mock backend is active.
- Network tools: capture, rules (block, mock, modify_headers, redirect, delay), conditions, HAR, cookies, console,
  replay, page control; MCP tools `net_replay`, `set_session_user_agent`, `set_session_proxy` (51 tools in total).
- Per-session default User-Agent and per-session proxy (own WebView2 environment and data folder per proxy);
  global proxy setting (applies after restart). SQLite migration v3.
- Session export/import (`.flux-session`, Argon2id + XChaCha20-Poly1305, encrypted by default), cookies.txt and
  JSON cookie import/export, native file picker (`pick_file`); per-tab device emulation with presets (persisted;
  SQLite migration v4); global/tab/session User-Agent scopes with defined precedence; 6 new MCP tools.
  See docs/SESSION_IO.md.

### Fixed
- A booting tab no longer flips to Active when its about:blank placeholder finishes; blank tabs no longer stay Loading.
- Network rules, capture and conditions now apply to a tab's very first request (views start at about:blank, CDP
  setup is awaited, then the URL loads).
