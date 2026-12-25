// Shared by the service worker, the popup and the options page. Run with `runProbe("worker")` etc.
// Each result is [status, detail]: ok | empty | absent | throws | hang. "empty" = resolved with no data.
// ORIGIN is the local test server the harness starts.
const ORIGIN = "http://127.0.0.1:8791";

function brief(v) {
  let s;
  try { s = JSON.stringify(v); } catch { s = String(v); }
  return s === undefined ? "undefined" : s.length > 260 ? s.slice(0, 260) + "..." : s;
}

async function one(fn, ms = 4000) {
  let timer;
  try {
    const v = await Promise.race([
      (async () => fn())(),
      new Promise((_, rej) => { timer = setTimeout(() => rej(new Error("__hang__")), ms); }),
    ]);
    if (v === "__absent__") return ["absent", ""];
    const empty = v === undefined || v === null || (Array.isArray(v) && !v.length) ||
      (typeof v === "object" && !Array.isArray(v) && !Object.keys(v).length);
    return [empty ? "empty" : "ok", brief(v)];
  } catch (e) {
    const m = String(e && e.message || e);
    return m === "__hang__" ? ["hang", `no answer in ${ms} ms`] : ["throws", m.slice(0, 260)];
  } finally {
    clearTimeout(timer);
  }
}

// Callback-style APIs: resolves with the value or rejects with lastError.
const cb = (f) => new Promise((res, rej) => f((v) => {
  const e = chrome.runtime.lastError;
  e ? rej(new Error(e.message)) : res(v === undefined ? "done" : v);
}));

const tabBrief = (t) => t && ({ id: t.id, w: t.windowId, i: t.index, active: t.active, url: t.url, title: t.title });

// The tab the content script of the fixture page reports from (stored by sw.js).
async function senderTab() {
  const { lastSender } = await chrome.storage.local.get("lastSender");
  return lastSender;
}
async function targetTabId() {
  const q = await chrome.tabs.query({}).catch(() => []);
  const hit = q.find((t) => (t.url || "").startsWith(ORIGIN));
  if (hit) return hit.id;
  const s = await senderTab();
  if (s && s.tab) return s.tab.id;
  throw new Error("no tab id available from tabs.query or sender.tab");
}

async function runProbe(ctx) {
  const c = chrome;
  const r = {};
  const t = async (name, fn, ms) => { r[name] = await one(fn, ms); };
  const ns = (name) => name.split(".").reduce((o, k) => o && o[k], c);

  const namespaces = ["action", "alarms", "bookmarks", "browsingData", "commands", "contextMenus", "cookies",
    "debugger", "declarativeContent", "declarativeNetRequest", "devtools", "downloads", "extension", "fontSettings",
    "history", "i18n", "identity", "idle", "management", "notifications", "offscreen", "omnibox", "pageCapture",
    "permissions", "power", "privacy", "proxy", "readingList", "runtime", "scripting", "search", "sessions",
    "sidePanel", "storage", "system", "tabCapture", "tabGroups", "tabs", "topSites", "tts", "userScripts",
    "webNavigation", "webRequest", "windows"];
  r["namespaces.present"] = ["ok", namespaces.filter((n) => ns(n)).join(" ")];
  r["namespaces.missing"] = ["ok", namespaces.filter((n) => !ns(n)).join(" ")];

  // ---- tabs / windows ----
  await t("tabs.query({active,currentWindow})", async () => (await c.tabs.query({ active: true, currentWindow: true })).map(tabBrief));
  await t("tabs.query({active,lastFocusedWindow})", async () => (await c.tabs.query({ active: true, lastFocusedWindow: true })).map(tabBrief));
  await t("tabs.query({})", async () => (await c.tabs.query({})).map(tabBrief));
  await t("tabs.query({url})", async () => (await c.tabs.query({ url: "http://127.0.0.1/*" })).map(tabBrief));
  await t("tabs.getCurrent", async () => tabBrief(await c.tabs.getCurrent()));
  await t("tabs.get(target)", async () => tabBrief(await c.tabs.get(await targetTabId())));
  await t("sender.tab (content script message)", async () => { const s = await senderTab(); return s && { tab: tabBrief(s.tab), frameId: s.frameId, documentId: !!s.documentId }; });
  await t("tabs.sendMessage", async () => c.tabs.sendMessage(await targetTabId(), { type: "ping", from: ctx }));
  await t("tabs.connect", async () => { const id = await targetTabId(); return new Promise((res, rej) => { const p = c.tabs.connect(id, { name: "probe" }); p.onMessage.addListener(res); p.onDisconnect.addListener(() => rej(new Error("disconnected: " + (c.runtime.lastError && c.runtime.lastError.message)))); p.postMessage({ type: "ping" }); }); });
  await t("scripting.executeScript(ISOLATED)", async () => (await c.scripting.executeScript({ target: { tabId: await targetTabId() }, func: () => ({ href: location.href, title: document.title }) })).map((x) => x.result));
  await t("scripting.executeScript(MAIN)", async () => (await c.scripting.executeScript({ target: { tabId: await targetTabId() }, world: "MAIN", func: () => window.__pageVar || "no page var" })).map((x) => x.result));
  await t("scripting.insertCSS", async () => { await c.scripting.insertCSS({ target: { tabId: await targetTabId() }, css: "body{outline:3px solid red}" }); return "done"; });
  await t("tabs.insertZoom get/setZoom", async () => { const id = await targetTabId(); await c.tabs.setZoom(id, 1.25); const z = await c.tabs.getZoom(id); await c.tabs.setZoom(id, 1); return z; });
  await t("tabs.captureVisibleTab", async () => { const d = await c.tabs.captureVisibleTab({ format: "png" }); return d && { bytes: d.length, head: d.slice(0, 22) }; }, 6000);
  await t("tabs.detectLanguage", async () => c.tabs.detectLanguage(await targetTabId()));
  await t("windows.getCurrent", async () => { const w = await c.windows.getCurrent({ populate: true }); return { id: w.id, type: w.type, focused: w.focused, l: w.left, t: w.top, w: w.width, h: w.height, tabs: (w.tabs || []).map((x) => x.id) }; });
  await t("windows.getAll", async () => (await c.windows.getAll({ populate: true })).map((w) => ({ id: w.id, type: w.type, tabs: (w.tabs || []).length, w: w.width })));
  await t("windows.getLastFocused", async () => { const w = await c.windows.getLastFocused(); return { id: w.id, type: w.type, w: w.width }; });
  await t("tabGroups.query", async () => c.tabGroups.query({}));
  await t("tabs.group", async () => c.tabs.group({ tabIds: [await targetTabId()] }));
  await t("sessions.getRecentlyClosed", async () => c.sessions.getRecentlyClosed());

  // ---- action ----
  await t("action.setBadgeText/getBadgeText", async () => { await c.action.setBadgeText({ text: "7" }); return c.action.getBadgeText({}); });
  await t("action.setBadgeBackgroundColor/get", async () => { await c.action.setBadgeBackgroundColor({ color: "#ff0000" }); return c.action.getBadgeBackgroundColor({}); });
  await t("action.setTitle/getTitle", async () => { await c.action.setTitle({ title: "changed" }); return c.action.getTitle({}); });
  await t("action.setIcon", async () => { const cv = new OffscreenCanvas(16, 16); const g = cv.getContext("2d"); g.fillRect(0, 0, 16, 16); await c.action.setIcon({ imageData: g.getImageData(0, 0, 16, 16) }); return "done"; });
  await t("action.getUserSettings", async () => c.action.getUserSettings());
  await t("action.openPopup", async () => { await c.action.openPopup(); return "done"; });

  // ---- UI-ish ----
  await t("contextMenus.create", async () => { await cb((d) => c.contextMenus.removeAll(d)); await cb((d) => c.contextMenus.create({ id: "probe-all", title: "PROBE menu item", contexts: ["all"] }, d)); await cb((d) => c.contextMenus.create({ id: "probe-sel", title: "PROBE selection %s", contexts: ["selection"] }, d)); return "created"; });
  await t("notifications.getPermissionLevel", async () => cb((d) => c.notifications.getPermissionLevel(d)));
  await t("notifications.create", async () => cb((d) => c.notifications.create("probe-" + ctx, { type: "basic", iconUrl: "icon.png", title: "PROBE notification " + ctx, message: "hello" }, d)));
  await t("notifications.getAll", async () => cb((d) => c.notifications.getAll(d)));
  await t("commands.getAll", async () => c.commands.getAll());
  await t("sidePanel.getOptions", async () => c.sidePanel.getOptions({}));
  await t("sidePanel.setPanelBehavior", async () => { await c.sidePanel.setPanelBehavior({ openPanelOnActionClick: false }); return "done"; });
  await t("sidePanel.open", async () => { const s = await senderTab(); await c.sidePanel.open({ tabId: s && s.tab ? s.tab.id : await targetTabId() }); return "done"; });
  await t("omnibox.setDefaultSuggestion", async () => { c.omnibox.setDefaultSuggestion({ description: "probe" }); return "done"; });
  await t("search.query", async () => { await c.search.query({ text: "flux-probe", disposition: "CURRENT_TAB", tabId: -5 }); return "done"; });
  await t("runtime.getContexts", async () => (await c.runtime.getContexts({})).map((x) => ({ type: x.contextType, tabId: x.tabId, url: x.documentUrl && x.documentUrl.split("/").pop() })));
  await t("offscreen.createDocument", async () => { if (!(await c.offscreen.hasDocument?.())) await c.offscreen.createDocument({ url: "offscreen.html", reasons: ["DOM_PARSER"], justification: "probe" }); return (await c.runtime.getContexts({ contextTypes: ["OFFSCREEN_DOCUMENT"] })).length; });
  await t("extension.getViews", async () => (c.extension.getViews ? c.extension.getViews().map((v) => v.location.pathname) : "__absent__"));
  await t("extension.isAllowedIncognitoAccess", async () => String(await c.extension.isAllowedIncognitoAccess()));
  await t("extension.isAllowedFileSchemeAccess", async () => String(await c.extension.isAllowedFileSchemeAccess()));

  // ---- messaging / storage / permissions ----
  await t("runtime.sendMessage(worker)", async () => (ctx === "worker" ? "n/a (self)" : c.runtime.sendMessage({ type: "echo", from: ctx })));
  await t("runtime.connect port", async () => (ctx === "worker" ? "n/a (self)" : new Promise((res) => { const p = c.runtime.connect({ name: "echo" }); p.onMessage.addListener(res); p.postMessage("hi"); })));
  await t("storage.local", async () => { await c.storage.local.set({ ["k_" + ctx]: 1 }); return c.storage.local.get("k_" + ctx); });
  await t("storage.sync", async () => { await c.storage.sync.set({ ["k_" + ctx]: 1 }); return c.storage.sync.get("k_" + ctx); });
  await t("storage.session", async () => { await c.storage.session.set({ ["k_" + ctx]: 1 }); return c.storage.session.get("k_" + ctx); });
  await t("storage.managed", async () => c.storage.managed.get(null));
  await t("permissions.getAll", async () => { const p = await c.permissions.getAll(); return { n: p.permissions.length, o: p.origins }; });
  await t("permissions.contains(tabs)", async () => String(await c.permissions.contains({ permissions: ["tabs"] })));
  await t("permissions.request(optional, no gesture)", async () => String(await c.permissions.request({ permissions: ["geolocation"] })));
  await t("runtime.getPlatformInfo", async () => c.runtime.getPlatformInfo());
  await t("i18n.getUILanguage", async () => c.i18n.getUILanguage());

  // ---- data APIs ----
  await t("cookies.set/get", async () => { await c.cookies.set({ url: ORIGIN + "/", name: "probe_" + ctx, value: "1" }); return (await c.cookies.getAll({ url: ORIGIN + "/" })).map((x) => x.name); });
  await t("cookies.getAllCookieStores", async () => c.cookies.getAllCookieStores());
  await t("history.addUrl/search", async () => { await c.history.addUrl({ url: ORIGIN + "/added-by-" + ctx }); return (await c.history.search({ text: "", maxResults: 5, startTime: 0 })).map((x) => x.url); });
  await t("bookmarks.getTree", async () => (await c.bookmarks.getTree()).map((n) => ({ id: n.id, children: (n.children || []).map((x) => x.title) })));
  await t("bookmarks.create", async () => { const b = await c.bookmarks.create({ title: "probe-" + ctx, url: ORIGIN + "/bm" }); return { id: b.id, parent: b.parentId }; });
  await t("readingList.query", async () => c.readingList.query({}));
  await t("topSites.get", async () => c.topSites.get());
  await t("downloads.search", async () => (await c.downloads.search({ limit: 3 })).map((d) => d.state));
  await t("downloads.download", async () => c.downloads.download({ url: ORIGIN + "/file.txt", filename: "dl-probe-" + ctx + ".txt", conflictAction: "overwrite", saveAs: false }), 6000);
  await t("management.getSelf", async () => { const s = await c.management.getSelf(); return { type: s.installType, enabled: s.enabled }; });
  await t("management.getAll", async () => (await c.management.getAll()).map((x) => x.name));
  await t("identity.getRedirectURL", async () => c.identity.getRedirectURL());
  await t("identity.getProfileUserInfo", async () => c.identity.getProfileUserInfo());
  await t("identity.getAuthToken", async () => c.identity.getAuthToken({ interactive: false }));
  await t("identity.launchWebAuthFlow(non-interactive)", async () => c.identity.launchWebAuthFlow({ url: ORIGIN + "/oauth?redirect=" + encodeURIComponent(c.identity.getRedirectURL()), interactive: false }), 8000);
  await t("webNavigation.getAllFrames", async () => c.webNavigation.getAllFrames({ tabId: await targetTabId() }));
  await t("alarms.create/getAll", async () => { await c.alarms.create("probe-" + ctx, { delayInMinutes: 30 }); return (await c.alarms.getAll()).map((a) => a.name); });
  await t("idle.queryState", async () => c.idle.queryState(60));
  await t("browsingData.settings", async () => { const s = await c.browsingData.settings(); return Object.keys(s); });
  await t("privacy.websites.get", async () => c.privacy.websites.thirdPartyCookiesAllowed.get({}));
  await t("proxy.settings.get", async () => c.proxy.settings.get({}));
  await t("fontSettings.getFontList", async () => (await c.fontSettings.getFontList()).length);
  await t("tts.getVoices", async () => (await c.tts.getVoices()).length);
  await t("system.display.getInfo", async () => (await c.system.display.getInfo()).length);
  await t("power.requestKeepAwake", async () => { c.power.requestKeepAwake("display"); c.power.releaseKeepAwake(); return "done"; });
  await t("debugger.getTargets", async () => (await c.debugger.getTargets()).map((x) => ({ type: x.type, tabId: x.tabId })).slice(0, 8));
  await t("debugger.attach", async () => { const tabId = await targetTabId(); await c.debugger.attach({ tabId }, "1.3"); await c.debugger.detach({ tabId }); return "attached+detached"; });
  await t("pageCapture.saveAsMHTML", async () => { const b = await c.pageCapture.saveAsMHTML({ tabId: await targetTabId() }); return b && { size: b.size }; });
  await t("tabCapture.getMediaStreamId", async () => c.tabCapture.getMediaStreamId({ targetTabId: await targetTabId() }));
  await t("userScripts.getScripts", async () => { const s = await c.userScripts.getScripts(); return { count: s.length }; });
  await t("userScripts.register", async () => { await c.userScripts.unregister().catch(() => {}); await c.userScripts.register([{ id: "u1", matches: ["http://127.0.0.1/*"], js: [{ code: "document.documentElement.dataset.dlUs='1'" }] }]); return "registered"; });
  await t("declarativeNetRequest.getEnabledRulesets", async () => c.declarativeNetRequest.getEnabledRulesets());
  await t("declarativeNetRequest.updateDynamicRules", async () => { await c.declarativeNetRequest.updateDynamicRules({ removeRuleIds: [100], addRules: [{ id: 100, priority: 1, action: { type: "block" }, condition: { urlFilter: "blocked-dynamic", resourceTypes: ["xmlhttprequest"] } }] }); return (await c.declarativeNetRequest.getDynamicRules()).length; });
  await t("declarativeNetRequest.getMatchedRules", async () => (await c.declarativeNetRequest.getMatchedRules({})).rulesMatchedInfo.length);
  await t("declarativeContent.onPageChanged.addRules", async () => cb((d) => c.declarativeContent.onPageChanged.removeRules(undefined, () => c.declarativeContent.onPageChanged.addRules([{ conditions: [new c.declarativeContent.PageStateMatcher({ pageUrl: { hostEquals: "127.0.0.1" } })], actions: [new c.declarativeContent.ShowAction()] }], d))));
  await t("nativeMessaging.sendNativeMessage(missing host)", async () => c.runtime.sendNativeMessage("com.flux.probe.missing", { a: 1 }));
  return r;
}

// Calls that open windows / navigate: run one at a time so the harness can look at the result.
async function disrupt(name) {
  const c = chrome;
  const ops = {
    "tabs.create": () => c.tabs.create({ url: ORIGIN + "/page.html?created=tabs", active: true }).then(tabBrief),
    "tabs.create(extension page)": () => c.tabs.create({ url: c.runtime.getURL("page.html?created=ext") }).then(tabBrief),
    "tabs.update": async () => tabBrief(await c.tabs.update(await targetTabId(), { url: ORIGIN + "/page.html?updated=1" })),
    "tabs.reload": async () => { await c.tabs.reload(await targetTabId()); return "done"; },
    "tabs.duplicate": async () => tabBrief(await c.tabs.duplicate(await targetTabId())),
    "tabs.remove": async () => { await c.tabs.remove(await targetTabId()); return "done"; },
    "windows.create": () => c.windows.create({ url: ORIGIN + "/page.html?created=window", type: "popup", width: 420, height: 320 }).then((w) => w && { id: w.id, type: w.type, tabs: (w.tabs || []).map((x) => x.id) }),
    "windows.create(normal)": () => c.windows.create({ url: ORIGIN + "/page.html?created=normal" }).then((w) => w && { id: w.id, type: w.type }),
    "runtime.openOptionsPage": async () => { await c.runtime.openOptionsPage(); return "done"; },
    "identity.launchWebAuthFlow(interactive)": () => c.identity.launchWebAuthFlow({ url: ORIGIN + "/oauth?redirect=" + encodeURIComponent(c.identity.getRedirectURL()), interactive: true }),
  };
  return one(ops[name], 8000);
}

async function events() {
  const { events: e } = await chrome.storage.local.get("events");
  return e || {};
}
