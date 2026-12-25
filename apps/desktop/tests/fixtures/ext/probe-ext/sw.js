/* Service worker of the API probe: registers every listener at top level (so events can wake it) and logs
   what fires into storage.local "events" as {name: {n, last}}. */
importScripts("probe.js");

const BOOT = Date.now();
let queue = Promise.resolve();
function log(name, detail) {
  queue = queue.then(async () => {
    const { events: e = {} } = await chrome.storage.local.get("events");
    e[name] = { n: (e[name]?.n || 0) + 1, last: detail === undefined ? null : JSON.stringify(detail).slice(0, 300), at: Date.now() };
    await chrome.storage.local.set({ events: e });
  }).catch(() => {});
}
log("worker.boot", { BOOT });

function on(path, fn, ...extra) {
  const ev = path.split(".").reduce((o, k) => o && o[k], chrome);
  if (!ev) return log("listener-missing:" + path);
  try {
    ev.addListener(fn || ((a, b) => { log(path, [a, b]); }), ...extra);
  } catch (err) {
    log("listener-error:" + path, String(err.message || err));
  }
}

on("runtime.onInstalled", (d) => log("runtime.onInstalled", d.reason));
on("runtime.onStartup");
on("action.onClicked", (tab) => log("action.onClicked", tab && { id: tab.id, url: tab.url }));
on("commands.onCommand", (c, tab) => log("commands.onCommand", [c, tab && tab.id]));
on("contextMenus.onClicked", (info, tab) => log("contextMenus.onClicked", [info.menuItemId, info.pageUrl, tab && tab.id]));
on("alarms.onAlarm", (a) => log("alarms.onAlarm", a.name));
on("notifications.onClicked");
on("tabs.onCreated", (t) => log("tabs.onCreated", { id: t.id, url: t.url || t.pendingUrl }));
on("tabs.onUpdated", (id, info, t) => { if (info.status === "complete") log("tabs.onUpdated(complete)", [id, t.url]); });
on("tabs.onActivated");
on("tabs.onRemoved");
on("windows.onCreated", (w) => log("windows.onCreated", { id: w.id, type: w.type }));
on("windows.onFocusChanged");
on("webNavigation.onCommitted", (d) => { if (d.frameId === 0) log("webNavigation.onCommitted", [d.tabId, d.url]); });
on("webRequest.onBeforeRequest", (d) => log("webRequest.onBeforeRequest", [d.tabId, d.type, d.url]), { urls: ["http://127.0.0.1/*"] });
on("webRequest.onHeadersReceived", (d) => log("webRequest.onHeadersReceived", [d.statusCode, d.url]), { urls: ["http://127.0.0.1/*"] }, ["responseHeaders"]);
// Blocking listener: MV3 only allows it for policy-installed extensions.
try {
  chrome.webRequest.onBeforeRequest.addListener(
    (d) => { log("webRequest.blocking-listener-called", d.url); return { cancel: true }; },
    { urls: ["http://127.0.0.1/*blocked-by-webrequest*"] }, ["blocking"]);
  log("webRequest.blocking-listener-registered");
} catch (err) {
  log("webRequest.blocking-listener-error", String(err.message || err));
}
on("cookies.onChanged", (c) => log("cookies.onChanged", c.cookie.name));
on("downloads.onCreated", (d) => log("downloads.onCreated", [d.url, d.state]));
on("downloads.onChanged", (d) => log("downloads.onChanged", d));
on("history.onVisited", (h) => log("history.onVisited", h.url));
on("bookmarks.onCreated");
on("omnibox.onInputEntered");
on("declarativeNetRequest.onRuleMatchedDebug", (i) => log("dnr.onRuleMatchedDebug", [i.rule.ruleId, i.request.url]));
on("webNavigation.onBeforeNavigate", (d) => { if (d.frameId === 0) log("webNavigation.onBeforeNavigate", [d.tabId, d.url]); });
on("idle.onStateChanged");

on("runtime.onMessage", (msg, sender, reply) => {
  if (msg && msg.type === "hello") {
    chrome.storage.local.set({ lastSender: { tab: sender.tab, frameId: sender.frameId, documentId: sender.documentId, url: sender.url } });
    reply({ tabId: sender.tab ? sender.tab.id : null });
    log("runtime.onMessage(hello)", { tab: sender.tab && sender.tab.id, url: sender.url });
    return true;
  }
  if (msg && msg.type === "echo") { reply({ echo: msg.from, hasTab: !!sender.tab, tabId: sender.tab && sender.tab.id }); return true; }
  if (msg && msg.type === "uptime") { reply({ BOOT, age: Date.now() - BOOT }); return true; }
});
on("runtime.onConnect", (port) => {
  log("runtime.onConnect", { name: port.name, tab: port.sender.tab && port.sender.tab.id });
  port.onMessage.addListener((m) => port.postMessage({ pong: m }));
});
