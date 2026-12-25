// ISOLATED world, document_start.
const de = document.documentElement;
de.dataset.dlIso = "1";
de.dataset.dlIsoEarly = String(!document.body);
de.dataset.dlSeesPageVar = String(typeof window.__pageVar);
chrome.runtime.sendMessage({ type: "hello" }).then((r) => { de.dataset.dlHello = JSON.stringify(r ?? null); })
  .catch((e) => { de.dataset.dlHello = "err " + e.message; });
chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (m && m.type === "ping") reply({ pong: m.from, href: location.href });
});
chrome.runtime.onConnect.addListener((p) => p.onMessage.addListener(() => p.postMessage({ pong: "port", href: location.href })));
