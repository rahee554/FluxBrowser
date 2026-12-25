// MAIN world, document_start.
window.__probeMain = true;
document.documentElement.dataset.dlMain = "1";
document.documentElement.dataset.dlMainHasRuntime = String(!!(window.chrome && window.chrome.runtime && window.chrome.runtime.id));
