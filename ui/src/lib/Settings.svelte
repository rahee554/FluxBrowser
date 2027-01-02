<script module lang="ts">
  // Where each Settings tab was left. The page is built anew on every visit to its tab.
  interface Place { sec: string; q: string; top: number }
  const places = new Map<string, Place>();
</script>

<script lang="ts">
  import { tick } from "svelte";
  import { activeTab, app } from "./store.svelte";
  import { ui, confirmDialog, setMemChip, toast } from "./ui.svelte";
  import { copyText, radios, send } from "./ipc.svelte";
  import type { InterfaceSettings, DevtoolsSide, MemorySaverSettings, PrivacySettings, SettingsPatch, UpdateView } from "./types";
  import { proxyError } from "./netopts";
  import { BUTTONS, RARE, TOOLS, usable, look, shows, dev, feat, FEATURES, DT_SIDES, windowsCalm } from "./edition";
  import { toggleButton } from "./actions";
  import { withHint } from "./shortcuts";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";
  import Customise from "./Customise.svelte";
  import Dns from "./Dns.svelte";
  import UserAgents from "./UserAgents.svelte";
  import SitePermissions from "./SitePermissions.svelte";
  import AppLinks from "./AppLinks.svelte";
  import ProfileSettings from "./ProfileSettings.svelte";
  import Passwords from "./Passwords.svelte";
  import { isLocked } from "./profiles.svelte";
  import ExtManager from "./ExtManager.svelte";

  // The Settings tab. Sections on the left, one column of cards on the right. Searching shows matching rows of every section.
  const NAV: [string, string][] = [["General", "gear"], ["Appearance", "paint"], ["Profiles", "user"], ["Passwords", "key"], ["Privacy and security", "shield"], ["Performance", "activity"], ["Extensions", "puzzle"], ["Developer", "code"], ["About", "info"]];
  const tab = activeTab(app.s)?.id ?? "";
  for (const id of places.keys()) if (!app.s.tabs.some((t) => t.id === id)) places.delete(id);
  const place: Place = places.get(tab) ?? { sec: "General", q: "", top: 0 };
  places.set(tab, place);
  let sec = $state(place.sec);
  let q = $state(place.q);
  $effect(() => { place.sec = sec; place.q = q; });
  const secs = $derived(q.trim() ? NAV.map(([n]) => n).filter((n) => n !== "Extensions") : [sec]);
  // A section can be requested before the page is shown (e.g. "Extensions" from the toolbar), and a heading in it: "Developer#Agent rules".
  $effect(() => {
    if (!ui.settingsSec) return;
    const [name, head] = ui.settingsSec.split("#");
    sec = NAV.some(([n]) => n === name) ? name! : "General"; q = ""; ui.settingsSec = null; back = 0;
    if (head) setTimeout(() => [...(content?.querySelectorAll("h2") ?? [])].find((h) => h.textContent === head)?.scrollIntoView({ block: "start" }), 60);
  });

  let content: HTMLElement | undefined = $state();
  let hits = $state(1);
  $effect(() => {
    const n = q.trim().toLowerCase();
    void [app.s.settings, secs];
    tick().then(() => {
      let found = 0;
      for (const card of content?.querySelectorAll<HTMLElement>("section") ?? []) {
        let any = false;
        for (const r of card.querySelectorAll<HTMLElement>(".set, [data-k]")) {
          const ok = !n || (r.textContent ?? "").toLowerCase().includes(n) || (r.dataset.k ?? "").includes(n);
          r.hidden = !ok;
          if (ok) { any = true; found++; }
        }
        card.hidden = !!n && !any;
      }
      hits = found;
    });
  });
  // A section starts at its top, except the one that is shown again.
  let back = place.top;
  $effect(() => { void sec; content?.scrollTo(0, back); back = 0; });

  const s = $derived(app.s.settings), m = $derived(app.s.metrics);
  const cache = $derived(s.cache), ms = $derived(s.memory_saver), sh = $derived(s.shields), pv = $derived(s.privacy);
  const up = $derived(app.s.update);
  const UPDATE: Record<UpdateView["state"], (u: UpdateView) => string> = {
    idle: () => "Not checked yet", checking: () => "Looking for a new version…", latest: () => "Flux is up to date",
    downloading: (u) => `Getting version ${u.version}: ${u.percent}%`, ready: (u) => `Version ${u.version} is ready`, error: () => "The update did not work",
  };
  const set = (x: SettingsPatch) => send({ cmd: "set_settings", settings: x });
  const UNLOAD: [number, string][] = [[0, "Never"], [30, "30 minutes"], [60, "1 hour"], [120, "2 hours"], [240, "4 hours"], [480, "8 hours"], [1440, "1 day"]];
  const setMs = (x: Partial<MemorySaverSettings>) => set({ memory_saver: x });

  // `{q}` is replaced with the typed words (browser.rs `search`).
  const ENGINES: [string, string][] = [["https://www.google.com/search?q={q}", "Google"], ["https://www.bing.com/search?q={q}", "Bing"], ["https://duckduckgo.com/?q={q}", "DuckDuckGo"], ["https://chatgpt.com/?q={q}", "ChatGPT"]];
  let custom = $state(false);
  const engine = $derived(custom || !ENGINES.some(([u]) => u === s.search_url) ? "custom" : s.search_url);
  const PRIV: [keyof PrivacySettings, string, string][] = [
    ["https_upgrade", "Always use secure connections", "Opens http addresses as https when the site supports it."],
    ["tracking_strict", "Strict tracking prevention", "Blocks more trackers. Some sites may not work as expected."],
    ["block_3p_cookies", "Block third-party cookies", "Takes effect after you restart Flux."],
    ["strip_params", "Remove tracking from links", "Deletes tags such as utm_source and fbclid from addresses."],
    ["gpc", "Ask sites not to sell or share my data", "Sends the Global Privacy Control signal."],
    ["webrtc_protect", "Hide my IP address in calls", "Turn this off if video calls do not connect."],
    ["password_save", "Fill in addresses and other forms", "Passwords have a page of their own."],
  ];
  const exe = $derived(app.s.agent?.exe ?? "flux.exe");
  // AI Agent Control: one line sets Flux up in an AI client.
  const setup = $derived(`claude mcp add flux -- "${exe}" --mcp`);
  const cdp = $derived(`const browser = await chromium.connectOverCDP("http://127.0.0.1:${app.s.debug_port}");`);
  const config = $derived(JSON.stringify({ mcpServers: { flux: { command: exe, args: ["--mcp"] } } }, null, 2));
  let copied = $state("");
  const copy = (what: string, text: string) => {
    if (!copyText(text)) return void toast("Could not copy. Select the text and press Ctrl+C.", "error");
    copied = what;
    setTimeout(() => (copied = ""), 1500);
  };
  const CAPS = [1024, 2048, 4096, 8192];
  const l = $derived(look());
  const sameLook = $derived(l.corners === "soft" && l.density === "normal" && l.tab_width === 240 && l.motion === "full" && l.tab_preview && [...l.hidden].sort().join() === RARE.join());
  const win = (p: Partial<InterfaceSettings>) => set({ interface: p });
  const SPOTS: [InterfaceSettings["toast_place"], string][] = [["top_left", "Top left"], ["top", "Top"], ["top_right", "Top right"], ["bottom_left", "Bottom left"], ["bottom", "Bottom"], ["bottom_right", "Bottom right"]];
  // Little windows in the real colours (app.css).
  const SHADES: ["grey" | "dark" | "black", string, string, string, string][] = [["grey", "Grey", "#1a1b1f", "#2d2e34", "#4b4d56"], ["dark", "Dark", "#0b0c0e", "#1e1f23", "#3a3b41"], ["black", "Black", "#000000", "#151517", "#353539"]];
  let nf = $state(""), as = $state(""), os = $state("");
  let px = $state(app.s.settings.proxy ?? "");
  const ago = (t?: number | null) => { if (!t) return "never"; const n = Math.round((Date.now() - t) / 60000); return n < 1 ? "just now" : n < 60 ? `${n} min ago` : n < 2880 ? `${Math.round(n / 60)} hours ago` : `${Math.round(n / 1440)} days ago`; };
  const mb = (v: number | null | undefined) => (v == null ? "Not measured yet" : v >= 1024 ? `${(v / 1024).toFixed(1)} GB` : `${Math.round(v)} MB`);
  function clearData(id: string, name: string) {
    confirmDialog({ title: `Clear data for “${name}”?`, danger: true, confirm: "Clear data",
      message: "Removes the cookies, site data and cache of this session only. You will be signed out of its sites.",
      onOk: () => send({ cmd: "clear_session_data", id }) });
  }
</script>

{#snippet text(label: string, note?: string)}<span class="tx"><span>{label}</span>{#if note}<span class="note">{note}</span>{/if}</span>{/snippet}
{#snippet sw(label: string, note: string, on: boolean, change: (v: boolean) => void, disabled = false)}
  <div class="set" class:off={disabled}>{@render text(label, note)}<button class="swt" role="switch" aria-checked={on} aria-label={label} {disabled} onclick={() => change(!on)}><i></i></button></div>
{/snippet}
{#snippet seg(label: string, note: string, opts: [string, string][], cur: string, pick: (v: string) => void)}
  <div class="set">{@render text(label, note)}
    <div class="seg" role="radiogroup" aria-label={label} use:radios>
      {#each opts as [v, l]}<button role="radio" aria-checked={cur === v} onclick={() => pick(v)}>{l}</button>{/each}
    </div></div>
{/snippet}

<div class="sheet" role="region" aria-label="Settings">
  <nav aria-label="Settings sections">
    <input class="field" type="search" placeholder="Search settings" aria-label="Search settings" bind:value={q} />
    {#each NAV as [n, icon]}<button aria-current={!q && sec === n ? "page" : undefined} onclick={() => { sec = n; q = ""; }}><Icon name={icon} />{n}</button>{/each}
  </nav>
  <div class="content" bind:this={content} onscroll={() => (place.top = content?.scrollTop ?? 0)}><div class="col">
    {#if !q}<h1>{sec}</h1>{:else if !hits}<p class="muted">No setting matches “{q}”.</p>{/if}

    {#if secs.includes("General")}
      <section>
        {@render seg("When Flux starts", "Tabs reopen without loading until you click them.", [["restore", "Reopen my tabs"], ["new_tab", "New tab"]], s.startup ?? "restore", (v) => set({ startup: v as "restore" | "new_tab" }))}
        <div class="set" data-k="default browser windows links other programs">{@render text("Default browser", app.s.default_browser === "yes" ? "Links in other programs open in Flux. In Windows you can choose Flux for PDF and SVG files too." : app.s.default_browser === "no" ? "Links in other programs open in another browser. Windows asks you to choose: pick Flux for HTTP and HTTPS, and for PDF and SVG files if you like." : "Only the installed Flux can be the default browser, not a portable copy.")}
          {#if app.s.default_browser}<button class="btn" onclick={() => send({ cmd: "default_browser" })}>Choose in Windows</button>{/if}</div>
      </section>
      <section><h2>Tabs</h2>
        {@render sw("Isolated tabs", "An isolated tab has its own cookies and sign-ins, for a second account on a website, and is named after it. Hold Ctrl and click the New tab button to open one. Every other new tab is a normal one.", feat("isolated_accounts"), (v) => set({ isolated_tabs: v, ...(!v && dev.on ? { developer: { isolated_accounts: false } } : {}) }))}
        {#if feat("isolated_accounts")}{@render sw("Ask which session to sign in with", "When a website signs you in through Google, Microsoft, Apple, Facebook or GitHub and an isolated tab has an account there too.", s.ask_session ?? true, (v) => set({ ask_session: v }))}{/if}
        {#if feat("isolated_accounts")}{@render sw("Button for a new isolated tab", "Beside the New tab button.", look().pinned.includes("isolated_tab"), (v) => win({ pinned: [...look().pinned.filter((x) => x !== "isolated_tab"), ...(v ? ["isolated_tab" as const] : [])] }))}{/if}
      </section>
      <section><h2>Search</h2>
        <div class="set" data-k="google bing duckduckgo chatgpt default">{@render text("Search engine", "Used for words typed in the address bar.")}
          <select class="field w" aria-label="Search engine" value={engine} onchange={(e) => { const v = e.currentTarget.value; custom = v === "custom"; if (!custom) set({ search_url: v }); }}>
            {#each ENGINES as [u, l]}<option value={u}>{l}</option>{/each}<option value="custom">Another one…</option></select></div>
        {#if engine === "custom"}
          <label class="set col2">{@render text("Search address", "Put {q} where the typed words go.")}
            <input class="field mono" value={s.search_url} placeholder={"https://example.com/search?q={q}"} onchange={(e) => set({ search_url: e.currentTarget.value.trim() })} /></label>
        {/if}
      </section>
      <section><h2>Network</h2>
        <label class="set col2">{@render text("Proxy", "Leave it empty to use none. Takes effect after you restart Flux.")}
          <input class="field mono" placeholder="http://host:port or socks5://host:port" aria-invalid={!!proxyError(px)} bind:value={px} onchange={() => { if (!proxyError(px)) set({ proxy: px.trim() || null }); }} />
          {#if proxyError(px)}<span class="err" role="alert">{proxyError(px)}</span>{/if}</label>
      </section>
    {/if}

    {#if secs.includes("Appearance")}
      <section>
        {@render seg("Theme", "", [["system", "Same as Windows"], ["light", "Light"], ["dark", "Dark"]], s.theme, (v) => set({ theme: v as "system" | "light" | "dark" }))}
        {#if s.theme !== "light"}
          <div class="set" data-k="dark black grey gray night oled amoled">{@render text("Dark colours", s.theme === "system" ? "Used when Windows is set to dark." : "")}
            <div class="shades" role="radiogroup" aria-label="Dark colours" use:radios>
              {#each SHADES as [v, n, bg, bar, line]}<button role="radio" aria-checked={(s.dark_shade ?? "dark") === v} onclick={() => set({ dark_shade: v })} style:--b={bg} style:--p={bar} style:--l={line}><i aria-hidden="true"><b></b></i>{n}</button>{/each}
            </div></div>
        {/if}
        {@render sw("Liquid glass", app.s.glass_on || s.glass === false ? "The desktop shines through the bars, and pages through menus and messages." : "This version of Windows cannot draw it behind the window. Menus and messages still use it.", s.glass ?? true, (v) => set({ glass: v }))}
      </section>
      <section><h2>Window</h2>
        {@render seg("Corners", "Of tabs, buttons, menus and the address bar.", [["square", "Square"], ["soft", "Soft"], ["round", "Round"]], l.corners, (v) => win({ corners: v as typeof l.corners }))}
        {@render seg("Height of the bars", "", [["compact", "Low"], ["normal", "Normal"], ["roomy", "High"]], l.density, (v) => win({ density: v as typeof l.density }))}
        {@render seg("Tab size", "", [["normal", "Normal"], ["compact", "Compact"], ["dots", "Icons only"]], s.tab_mode, (v) => set({ tab_mode: v as "normal" | "compact" | "dots" }))}
        {#if s.tab_mode === "normal"}<label class="set">{@render text("Widest tab")}<span class="rng"><input type="range" min="120" max="360" step="20" value={l.tab_width} onchange={(e) => win({ tab_width: +e.currentTarget.value })} />{l.tab_width} px</span></label>{/if}
        {@render seg("Ctrl+Tab", l.tab_switch === "off" ? "Goes to the next tab at once." : "Hold Ctrl to see your tabs as pictures, and let go on the one you want.", [["order", "In tab order"], ["recent", "Last used first"], ["off", "No pictures"]], l.tab_switch, (v) => win({ tab_switch: v as typeof l.tab_switch }))}
        {@render sw("Picture when pointing at a tab", "Shows the page, its address and its memory use.", l.tab_preview, (v) => win({ tab_preview: v }))}
        {@render seg("Pictures of private tabs", "In Ctrl+Tab and when pointing at a tab. For one tab: right-click it, Picture in previews.", [["hide", "Hide"], ["blur", "Blur"], ["show", "Show"]], l.private_picture, (v) => win({ private_picture: v as typeof l.private_picture }))}
        {@render seg("Animations", windowsCalm.current && l.motion === "full" ? "Windows is set to show no animations, so Flux shows none. Choose On to see them all the same." : l.motion === "always" ? "Also when Windows shows none. Websites follow after a restart of Flux." : "Off makes every change instant.", [["full", "As Windows"], ["always", "On"], ["less", "Off"]], l.motion, (v) => win({ motion: v as "full" | "always" | "less" }))}
        <div class="set" data-k="alerts notifications toast position corner side">{@render text("Messages", "Where the notes of Flux appear on the page.")}
          <div class="spot" role="radiogroup" aria-label="Where messages appear" use:radios>
            {#each SPOTS as [v, n]}<button role="radio" aria-checked={l.toast_place === v} aria-label={n} title={n} onclick={() => { win({ toast_place: v }); toast("Messages appear here now"); }}><i></i></button>{/each}
          </div></div>
        {@render seg("How long they stay", "They wait while the pointer is on them.", [["short", "Short"], ["normal", "Normal"], ["long", "Long"]], l.toast_stay, (v) => win({ toast_stay: v as typeof l.toast_stay }))}
        {@render sw("Show the bookmarks bar", "Appears once you have a bookmark.", s.show_bookmarks_bar !== false, (v) => set({ show_bookmarks_bar: v }))}
        {@render sw("Show memory use in the toolbar", "", ui.memChip, setMemChip)}
        <div class="set block pad" data-k="hide show customise toolbar star forward reload">{@render text("Buttons", "What you hide here stays in the main menu or on its shortcut.")}
          <div class="btns">{#each BUTTONS.filter((b) => b.needs?.() ?? true) as b (b.key)}<button aria-pressed={shows(b.key)} onclick={() => toggleButton(b.key)}><Icon name={shows(b.key) ? "check" : "plus"} size={13} />{b.label}</button>{/each}</div></div>
        <div class="set">{@render text("Back to the original look", "")}<button class="btn" disabled={sameLook} onclick={() => win({ corners: "soft", density: "normal", tab_width: 240, motion: "full", tab_preview: true, hidden: RARE })}>Reset</button></div>
        {#if feat("isolated_accounts")}
          <label class="set">{@render text("Session dot size")}<span class="rng"><input type="range" min="6" max="12" value={s.dot_size} onchange={(e) => set({ dot_size: +e.currentTarget.value })} />{s.dot_size} px</span></label>
          <label class="set">{@render text("Group line")}<span class="rng"><input type="range" min="1" max="4" value={s.group_line_px} onchange={(e) => set({ group_line_px: +e.currentTarget.value })} />{s.group_line_px} px</span></label>
        {/if}
      </section>
      <section><h2>New tab page and colours</h2>
        <div class="set block pad" data-k="background color colour wallpaper picture gradient accent clock bookmarks visited"><Customise /></div>
      </section>
    {/if}

    {#if secs.includes("Profiles")}<ProfileSettings />{/if}

    {#if secs.includes("Passwords")}<Passwords />{/if}

    {#if secs.includes("Privacy and security")}
      <section>
        <div class="set" data-k="delete history cookies cache">{@render text("Clear browsing data", "History, cookies, cache and the download list.")}<button class="btn" title={withHint("Clear browsing data", "clear_data")} onclick={() => (ui.clearData = true)}>Clear data…</button></div>
      </section>
      {#if sh && pv}
        <section><h2>Ads and trackers</h2>
          {@render sw("Block ads and trackers", "You can turn this off for one site from the shield in the toolbar.", sh.enabled, (v) => set({ shields: { enabled: v } }))}
          {@render sw("Hide empty ad spaces", "Removes the gaps that blocked ads leave on a page.", sh.cosmetic, (v) => set({ shields: { cosmetic: v } }), !sh.enabled)}
          <details class="set block"><summary>{@render text("Filter lists", `${sh.lists.filter((l) => l.enabled).length} of ${sh.lists.length} in use`)}<Icon name="down" /></summary>
            <ul>{#each sh.lists as l (l.id)}
              <li><label><input type="checkbox" checked={l.enabled} disabled={!sh.enabled} onchange={(e) => set({ shields: { lists: [{ id: l.id, enabled: e.currentTarget.checked }] } })} />
                <span class="tx"><span>{l.name ?? l.id}</span><span class="note">{l.enabled ? `${(l.rules ?? 0).toLocaleString()} rules, updated ${ago(l.last_updated)}` : "Off"}</span>
                {#if l.error}<span class="err" role="alert">{l.error}</span>{/if}</span></label></li>
            {/each}</ul>
            <button class="btn" onclick={() => send({ cmd: "shield_update_lists" })}>Update lists now</button></details>
        </section>
        <section><h2>Privacy</h2>
          {#each PRIV as [k, label, note]}{@render sw(label, note, pv[k], (v) => set({ privacy: { [k]: v } }))}{/each}
        </section>
      {/if}
      <section><h2>DNS</h2><Dns /></section>
      <UserAgents />
      <section><h2>Links to other apps</h2><AppLinks /></section>
      <SitePermissions all={!q} />
      {#if feat("isolated_accounts")}
        <section><h2>Sessions</h2>
          {#each app.s.sessions.filter((x) => !x.temporary && !isLocked(x)) as x (x.id)}
            <div class="set"><span class="acc"><i style:background={x.color ?? "var(--dot-neutral)"}></i><span class="truncate">{x.name}</span></span><button class="btn" onclick={() => clearData(x.id, x.name)}>Clear data…</button></div>
          {/each}
        </section>
      {/if}
    {/if}

    {#if secs.includes("Performance")}
      <section>
        <div class="set">{@render text("Memory in use", `${m.live_webviews} ${m.live_webviews === 1 ? "page" : "pages"} loaded, ${app.s.tabs.length} ${app.s.tabs.length === 1 ? "tab" : "tabs"} open`)}<b class="num">{mb(m.total_mem_mb ?? null)}</b><button class="btn" onclick={() => (ui.tasks = true)}>Task manager</button></div>
        {@render seg("Balance", "Eco uses the least memory. Performance keeps more tabs ready.", [["eco", "Eco"], ["balanced", "Balanced"], ["performance", "Performance"]], s.perf_mode, (v) => set({ perf_mode: v as "eco" | "balanced" | "performance" }))}
      </section>
      {#if ms}
        <section><h2>Memory saver</h2>
          {@render seg("Background tabs", "Tabs you are not using are paused. They keep their place and do not reload. Tabs that play sound, load or are pinned are left alone.", [["off", "Off"], ["balanced", "Balanced"], ["max", "Maximum"], ["custom", "Custom"]], ms.mode, (v) => setMs({ mode: v as MemorySaverSettings["mode"] }))}
          {#if ms.mode === "custom"}
            <div class="set col2">{@render text("Seconds in the background before a tab is", "A tab that is put to sleep loads again when you open it.")}
              <span class="three">{#each [["trim_s", "trimmed"], ["freeze_s", "paused"], ["idle_s", "put to sleep"]] as [k, l]}
                <label>{l}<input class="field" type="number" min="5" step="5" value={ms[k as "trim_s"]} onchange={(e) => setMs({ [k]: Math.max(5, +e.currentTarget.value || 5) })} /></label>{/each}</span></div>
          {/if}
          {#if ms.mode === "balanced" || ms.mode === "max"}
            <label class="set" data-k="unload memory hours sleep">{@render text("Unload tabs you have not used for", "A paused tab uses no processor time but keeps its memory. Unloading gives that back. The page loads again when you open the tab, at the same place and with what you typed, except passwords. Pinned tabs, messaging sites and tabs that play sound stay.")}
              <select class="field w" value={ms.unload_min} onchange={(e) => setMs({ unload_min: +e.currentTarget.value })}>{#each UNLOAD as [v, l] (v)}<option value={v}>{l}</option>{/each}{#if !UNLOAD.some(([v]) => v === ms.unload_min)}<option value={ms.unload_min}>{ms.unload_min} minutes</option>{/if}</select></label>
          {/if}
          <div class="set" data-k="ram limit">{@render text("Memory limit", "Above it, the tabs you used least go to sleep first. A sleeping tab loads again when you open it.")}
            <select class="field w" aria-label="Memory limit" value={ms.ram_cap_mb == null ? "off" : String(ms.ram_cap_mb)} onchange={(e) => setMs({ ram_cap_mb: e.currentTarget.value === "off" ? null : +e.currentTarget.value })}>
              <option value="off">No limit</option>{#each CAPS as v}<option value={String(v)}>{v / 1024} GB</option>{/each}
              {#if ms.ram_cap_mb != null && !CAPS.includes(ms.ram_cap_mb)}<option value={String(ms.ram_cap_mb)}>{ms.ram_cap_mb} MB</option>{/if}</select></div>
          {@render sw("Keep messaging sites running", "WhatsApp, Snapchat, Telegram and other sites you let send notifications get messages while their tab is in the background. The tab has to stay open.", ms.messengers, (v) => setMs({ messengers: v }))}
          {@render sw("Open pages faster", "Each tab keeps the page before the one you see, so Back and Forward open at once. Uses about 30 MB for each tab you browse in. Takes effect after you restart Flux.", ms.keep_page, (v) => setMs({ keep_page: v }))}
          {@render seg("Share memory between tabs of one website", "Several tabs of the same site, in the same session, run together and use less memory. Automatic does it only when it saves enough, and pauses the hidden ones sooner so that they do not slow down the one you see. If one crashes, they all load again. Takes effect after you restart Flux.", [["auto", "Automatic"], ["on", "Always"], ["off", "Never"]], ms.share_process ? "on" : ms.share_auto ? "auto" : "off", (v) => setMs({ share_process: v === "on", share_auto: v === "auto" }))}
          {#if ms.mode !== "off"}
            {@render sw("Step aside for games and full-screen apps", "While another program fills the screen, Flux pauses its tabs, pinned ones too. Sound, calls, downloads, screen recordings and messaging sites go on. Your page is there again when you come back.", ms.step_aside, (v) => setMs({ step_aside: v }))}
          {/if}
          {#if ms.mode === "balanced" || ms.mode === "max"}
            {@render sw("Learn which sites you come back to", "A site you use on most days stays loaded. A site you never come back to is unloaded after 10 minutes. This is kept on your computer only, without private tabs. Turning it off or clearing the history deletes it.", ms.habits, (v) => setMs({ habits: v }))}
          {/if}
          <div class="set col2">{@render text("Sites that always stay awake")}
            <form class="add" onsubmit={(e) => { e.preventDefault(); const h = nf.trim().toLowerCase().replace(/^https?:\/\//, "").split("/")[0]; if (h && !ms.never_freeze.includes(h)) setMs({ never_freeze: [...ms.never_freeze, h] }); nf = ""; }}>
              <input class="field" bind:value={nf} placeholder="example.com" aria-label="Site that always stays awake" /><button class="btn" type="submit" disabled={!nf.trim()}>Add</button></form>
            {#if ms.never_freeze.length}<span class="tags">{#each ms.never_freeze as h (h)}<span class="tag">{h}<button aria-label="Remove {h}" onclick={() => setMs({ never_freeze: ms.never_freeze.filter((x) => x !== h) })}><Icon name="x" size={14} /></button></span>{/each}</span>{/if}</div>
        </section>
      {/if}
      {#if cache}
        <section><h2>Cache</h2>
          <div class="set">{@render text("Cached files", "Copies of images and videos that make sites load faster.")}<b class="num">{mb(m.cache_mb)}</b><button class="btn" onclick={() => send({ cmd: "clear_cache_keep_logins" })}>Clear cache</button></div>
          {@render sw("Clean up old files automatically", "Saves disk space, but sites you visit again load slower. You stay signed in.", cache.smart_clean, (v) => set({ cache: { smart_clean: v } }))}
          <label class="set" class:off={!cache.smart_clean}>{@render text("Keep files from the last")}
            <select class="field w" disabled={!cache.smart_clean} value={cache.keep_minutes} onchange={(e) => set({ cache: { keep_minutes: +e.currentTarget.value } })}>{#each [10, 30, 60, 240] as v}<option value={v}>{v < 60 ? `${v} minutes` : v === 60 ? "hour" : `${v / 60} hours`}</option>{/each}</select></label>
          <label class="set">{@render text("Largest cache size")}
            <select class="field w" value={cache.max_mb} onchange={(e) => set({ cache: { max_mb: +e.currentTarget.value } })}>{#each [256, 512, 1024, 2048] as v}<option value={v}>{v >= 1024 ? `${v / 1024} GB` : `${v} MB`}</option>{/each}</select></label>
          {@render sw("Also clean offline storage of sites unused for 7 days", "", cache.trim_cachestorage, (v) => set({ cache: { trim_cachestorage: v } }), !cache.smart_clean)}
        </section>
      {/if}
    {/if}

    {#if secs.includes("Extensions")}<ExtManager />{/if}

    {#if secs.includes("Developer")}
      <section>{@render sw("Developer Mode", "Adds tools for building and testing sites. Everything else stays the same.", !!s.developer_mode, (v) => set({ developer_mode: v }))}
        {#if !s.developer_mode && app.s.debug_port}<div class="set">{@render text("Debugging port", `Still open on port ${app.s.debug_port}. Restart Flux to close it.`)}<button class="btn" onclick={() => send({ cmd: "restart" })}>Restart now</button><i class="live on"></i></div>{/if}</section>
      {#if s.developer_mode && s.developer}
        <section><h2>AI agents</h2>
          {@render sw("AI Agent Control", "Lets AI agents and other programs on this computer open tabs, read pages, click and type. They act as you, on every site you are signed in to, so switch it on only for programs you trust.", s.developer.agent_control, (v) => set({ developer: { agent_control: v } }))}
          {#if s.developer.agent_control}
            <div class="set">{@render text("Status", app.s.agent ? (app.s.agent.active ? "An agent is working now." : "Ready. Only this computer can connect, with a key that changes at every start.") : "Starting…")}<i class="live" class:on={app.s.agent?.active}></i></div>
            <div class="set col2" data-k="mcp claude setup command connect">{@render text("Connect Claude Code", "Run this once in a terminal.")}
              <span class="add"><code class="mono code">{setup}</code><button class="btn" onclick={() => copy("cmd", setup)}>{copied === "cmd" ? "Copied" : "Copy"}</button></span></div>
            <div class="set col2" data-k="mcp cursor vs code config json connect">{@render text("Connect another agent", "Cursor, VS Code and other apps with MCP support take this in their settings.")}
              <span class="add top"><code class="mono code">{config}</code><button class="btn" onclick={() => copy("json", config)}>{copied === "json" ? "Copied" : "Copy"}</button></span></div>
          {/if}
        </section>
        {#if s.developer.agent_control}
          {@const r = s.agent_rules ?? { only: false, sites: [], ask: false, signed_in: true, sessions: [] }}
          {@const rule = (agent_rules: Partial<typeof r>) => set({ agent_rules })}
          <section data-k="agent rules sites safety ask"><h2>Agent rules</h2>
            {@render sw("Ask me first", "Before an agent presses a button that pays, sends, publishes or deletes, runs its own scripts in a page, or touches sign-in data. It goes by the words on the button, so it can miss one.", r.ask, (v) => rule({ ask: v }))}
            {@render sw("Agents may use my sign-ins", "They can open tabs as you, on the sites you are signed in to. Off: they work in sessions of their own. Never the Secret profile.", r.signed_in, (v) => rule({ signed_in: v }))}
            {#if !r.signed_in}
              {@const all = app.s.sessions.filter((x) => !x.temporary && !x.home && !x.space?.secret)}
              {@const open = all.filter((x) => r.sessions.includes(x.id))}
              {@const rest = all.filter((x) => !r.sessions.includes(x.id))}
              <div class="set col2" data-k="agent session profile test account">{@render text("Sessions agents may use", "Open one up for testing. Agents are signed in there as you are.")}
                {#if rest.length}<span class="add"><select class="field" bind:value={os} aria-label="Session agents may use"><option value="">Choose a session</option>{#each rest as x (x.id)}<option value={x.id}>{x.name}</option>{/each}</select>
                  <button class="btn" disabled={!os} onclick={() => { rule({ sessions: [...open.map((x) => x.id), os] }); os = ""; }}>Add</button></span>{/if}
                {#if open.length}<span class="tags">{#each open as x (x.id)}<span class="tag">{x.name}<button aria-label="Remove {x.name}" onclick={() => rule({ sessions: open.filter((o) => o.id !== x.id).map((o) => o.id) })}><Icon name="x" size={14} /></button></span>{/each}</span>{:else}<span class="note">None, so agents work only in sessions of their own.</span>{/if}</div>
            {/if}
            {@render sw("Only these sites", "Agents can open and see nothing else.", r.only, (v) => rule({ only: v }))}
            {#if r.only}<div class="set col2">{@render text("Sites agents may use", "With everything under them. A port can be given, like localhost:5173.")}
              <form class="add" onsubmit={(e) => { e.preventDefault(); const h = as.trim(); if (h) rule({ sites: [...r.sites, h] }); as = ""; }}>
                <input class="field" bind:value={as} placeholder="example.com" aria-label="Site agents may use" /><button class="btn" type="submit" disabled={!as.trim()}>Add</button></form>
              {#if r.sites.length}<span class="tags">{#each r.sites as h (h)}<span class="tag">{h}<button aria-label="Remove {h}" onclick={() => rule({ sites: r.sites.filter((x) => x !== h) })}><Icon name="x" size={14} /></button></span>{/each}</span>{:else}<span class="note">No site yet, so agents can open nothing.</span>{/if}</div>{/if}
          </section>
        {/if}
        <section><h2>Playwright and Puppeteer scripts</h2>
          {@render sw("Debugging port", "Lets your own scripts connect to Flux. There is no password: while the port is open, any program on this computer can read and control your pages, private tabs included, with the accounts you are signed in to. It also needs about 100 MB more memory. It opens when you restart Flux and stays open until Flux closes.", s.developer.debug_port || !!app.s.debug_port, (v) => set({ developer: { debug_port: v, ...(v ? {} : { debug_port_keep: false }) } }), !!app.s.debug_port && !s.developer.debug_port)}
          {#if s.developer.debug_port || app.s.debug_port}{@render sw("Open it at every start", "", s.developer.debug_port_keep, (v) => set({ developer: { debug_port: v || !app.s.debug_port, debug_port_keep: v } }))}{/if}
          {#if s.developer.debug_port || app.s.debug_port}
            <div class="set">{@render text("Status", app.s.debug_port ? `Open on port ${app.s.debug_port} until Flux closes. Tabs in a session with its own proxy are not included.` : "Not open yet. Restart Flux to open it.")}{#if !app.s.debug_port}<button class="btn primary" onclick={() => send({ cmd: "restart" })}>Restart now</button>{:else if !s.developer.debug_port}<button class="btn" onclick={() => send({ cmd: "restart" })}>Close it now</button>{/if}<i class="live" class:on={!!app.s.debug_port}></i></div>
          {/if}
          {#if app.s.debug_port}
            <div class="set col2" data-k="playwright puppeteer cdp connect">{@render text("Connect Playwright", "Use this line in your script.")}
              <span class="add"><code class="mono code">{cdp}</code><button class="btn" onclick={() => copy("cdp", cdp)}>{copied === "cdp" ? "Copied" : "Copy"}</button></span></div>
          {/if}
        </section>
        <section><h2>Tools</h2>
          {#each FEATURES.filter((f) => f.key !== "agent_control" && f.key !== "debug_port") as f (f.key)}{@render sw(f.label, f.note, feat(f.key), (v) => set({ developer: { [f.key]: v } }))}
            {#if f.key === "devtools_shortcut" && s.developer.devtools_shortcut}{@render seg("DevTools open at", "", DT_SIDES.map(([v, l]) => [v, l]), s.devtools_side ?? "right", (v) => set({ devtools_side: v as DevtoolsSide }))}
              {@render sw("Esc closes DevTools", "While you work in them. Off: Esc opens and closes the console there, as in Chrome.", s.devtools_esc !== false, (v) => set({ devtools_esc: v }))}{/if}{/each}
          <div class="set block" data-k="developer tool button toolbar main bar pin isolated tab api interceptor">{@render text("Buttons in the main bar", "Give a tool a button of its own there. The one for isolated tabs stands beside the New tab button.")}
            <div class="btns">{#each TOOLS.filter(usable) as t (t.id)}{@const on = !!look().pinned.includes(t.id)}<button aria-pressed={on} onclick={() => win({ pinned: on ? look().pinned.filter((x) => x !== t.id) : [...look().pinned, t.id] })}><Icon name={on ? "check" : "plus"} size={13} />{t.label}</button>{/each}</div></div>
        </section>
        <section><h2>Network</h2><Dns /></section>
      {/if}
    {/if}

    {#if secs.includes("About")}
      <section><div class="set about"><Logo size={48} word />{@render text("", `Version ${up?.current ?? ""}${up?.copy === "portable" ? ", portable" : ""}`)}<button class="btn" onclick={() => (ui.shortcuts = true)}>Keyboard shortcuts</button></div></section>
      <section><h2>Updates</h2>
        {#if up && up.copy !== "source"}
          <div class="set" role="status">{@render text(UPDATE[up.state](up), up.state === "error" ? up.error ?? "" : up.state === "ready" ? "Your tabs come back after the restart. Or just close Flux when you are done." : up.copy === "portable" ? "Your data stays in the data folder beside the program." : "")}
            {#if up.state === "ready"}<button class="btn primary" onclick={() => send({ cmd: "update_install" })}>Restart now</button>
            {:else}<button class="btn" disabled={up.state === "checking" || up.state === "downloading"} onclick={() => send({ cmd: "update_check" })}>Check now</button>{/if}</div>
          {@render sw("Update automatically", "Flux asks GitHub for a new version when it starts and every 6 hours, and puts it in place when you close it.", s.auto_update !== false, (v) => set({ auto_update: v }))}
        {:else}<div class="set">{@render text("This copy does not update itself", "It was built from source. The installer and the portable version do.")}</div>{/if}
      </section>
    {/if}
  </div></div>
</div>

<style>
  .sheet { position: absolute; inset: 0; display: grid; grid-template-columns: 232px 1fr; background: var(--bg); }
  nav { display: flex; flex-direction: column; gap: 2px; padding: 20px 12px; overflow-y: auto; }
  nav .field { height: 32px; margin-bottom: 12px; flex: none; }
  nav button { display: flex; align-items: center; gap: 10px; height: 34px; padding: 0 10px; border-radius: var(--radius-sm); text-align: left; color: var(--text-muted); flex: none; }
  nav button:hover { background: var(--surface-3); color: var(--text); }
  nav button[aria-current] { background: var(--accent-soft); color: var(--accent); }
  /* The room of the scrollbar is always kept: a longer section does not push the column to the side. */
  .content { overflow-y: auto; scrollbar-gutter: stable; padding: 20px 24px 48px; }
  .col { max-width: 680px; margin: 0 auto; }
  h1 { margin: 4px 0 16px; font-size: 20px; font-weight: 600; }
  h2 { margin: 0 0 8px; font-size: 13px; font-weight: 600; }
  section { margin-bottom: 24px; }
  .content :global([hidden]) { display: none !important; }
  /* The rows of one section form one card. */
  .set { display: flex; align-items: center; gap: 16px; min-height: 52px; padding: 10px 16px; background: var(--surface); border: 1px solid var(--border); border-bottom-width: 0; }
  .set:first-child, h2 + .set { border-radius: var(--radius) var(--radius) 0 0; }
  .set:last-child { border-bottom-width: 1px; border-bottom-left-radius: var(--radius); border-bottom-right-radius: var(--radius); }
  .set.off .tx { color: var(--text-faint); }
  .tx { flex: 1; min-width: 0; display: grid; gap: 2px; text-align: left; }
  .note { font-size: 12px; line-height: 1.4; color: var(--text-muted); }
  .set.col2 { display: grid; gap: 8px; }
  .w { width: 180px; flex: none; }
  .btns { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 10px; }
  .btns button { display: flex; align-items: center; gap: 6px; height: 28px; padding: 0 12px 0 9px; border-radius: var(--r-full); border: 1px solid var(--border); color: var(--text-muted); font-size: 12.5px; }
  .btns button:hover { background: var(--surface-2); color: var(--text); }
  .btns button[aria-pressed="true"] { background: var(--accent-soft); border-color: transparent; color: var(--text); }
  /* A small window with six places in it. */
  .shades { display: flex; gap: 6px; }
  .shades button { display: grid; justify-items: center; gap: 5px; padding: 4px 4px 5px; border-radius: var(--radius); font-size: 12px; color: var(--text-muted); }
  .shades i { display: block; width: 76px; height: 46px; overflow: hidden; border-radius: 6px; background: var(--b); border: 1px solid #ffffff2b; }
  .shades b { display: block; height: 13px; background: linear-gradient(var(--l), var(--l)) 6px 4px / 26px 5px no-repeat, var(--p); }
  .shades button:hover { color: var(--text); }
  .shades button[aria-checked="true"] { color: var(--text); } .shades button[aria-checked="true"] i { outline: 2px solid var(--accent); outline-offset: 1px; }
  .shades button:focus-visible { box-shadow: var(--focus); }
  .spot { flex: none; display: grid; grid-template-columns: repeat(3, 30px); grid-template-rows: repeat(2, 22px); padding: 3px; border-radius: var(--radius-sm); background: var(--surface-2); }
  .spot button { display: grid; place-items: center; border-radius: calc(var(--radius-sm) - 1px); } .spot i { width: 16px; height: 6px; border-radius: 3px; background: var(--dot-neutral); transition: background var(--dur); }
  .spot button:hover { background: var(--surface-3); } .spot button[aria-checked="true"] i { background: var(--accent); } .spot button:focus-visible { box-shadow: var(--focus); }
  .pad { padding: 16px; }
  .num { font-weight: 600; font-variant-numeric: tabular-nums; }
  .rng { display: flex; align-items: center; gap: 10px; font-variant-numeric: tabular-nums; color: var(--text-muted); }
  .block { display: block; }
  summary { display: flex; align-items: center; gap: 16px; min-height: 30px; cursor: default; list-style: none; border-radius: var(--radius-sm); }
  details[open] summary :global(svg) { transform: rotate(180deg); }
  ul { list-style: none; margin: 8px 0 12px; padding: 0; }
  li label { display: flex; gap: 10px; padding: 6px 0; }
  li input { margin: 2px 0 0; width: 16px; height: 16px; }
  .err { font-size: 12px; color: var(--danger); }
  .add { display: flex; gap: 8px; align-items: center; }
  .add.top { align-items: start; }
  .code { flex: 1; min-width: 0; padding: 7px 10px; border-radius: var(--radius-sm); background: var(--surface-2); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .live { width: 8px; height: 8px; border-radius: 50%; background: var(--dot-neutral); }
  .live.on { background: var(--ok); }
  .three { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; font-size: 12px; color: var(--text-muted); }
  .three label { display: grid; gap: 4px; }
  .tags { display: flex; flex-wrap: wrap; gap: 6px; }
  .tag { display: flex; align-items: center; height: 26px; padding-left: 10px; border-radius: var(--r-full); background: var(--surface-2); font-size: 12px; }
  .tag button { display: grid; place-items: center; width: 26px; height: 26px; border-radius: var(--r-full); color: var(--text-muted); }
  .tag button:hover { color: var(--text); background: var(--surface-3); }
  .mono { font-family: var(--mono); font-size: 12px; }
  .acc { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; }
  .acc i { width: 10px; height: 10px; border-radius: 50%; }
  @media (max-width: 860px) {
    .sheet { grid-template-columns: 1fr; grid-template-rows: auto 1fr; }
    nav { flex-direction: row; padding: 10px 12px; overflow-x: auto; border-bottom: 1px solid var(--border); }
    nav .field { width: 160px; margin: 0 8px 0 0; }
    .set:has(.seg) { flex-wrap: wrap; }
  }
</style>
