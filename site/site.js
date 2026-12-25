// Optional. Without it the menu is always open and the whole shortcut list shows.
const button = document.querySelector("button.menu");
if (button) {
  const top = button.closest(".top");
  const set = (open) => {
    button.setAttribute("aria-expanded", String(open));
    top.classList.toggle("open", open);
  };
  button.hidden = false;
  top.classList.add("js");
  button.addEventListener("click", () => set(button.getAttribute("aria-expanded") !== "true"));
  document.querySelector("#nav").addEventListener("click", (e) => { if (e.target.closest("a")) set(false); });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && top.classList.contains("open")) { set(false); button.focus(); }
  });
}

const filter = document.getElementById("filter");
if (filter) {
  filter.parentElement.hidden = false;
  filter.addEventListener("input", () => {
    const q = filter.value.trim().toLowerCase();
    let shown = 0;
    for (const group of document.querySelectorAll("[data-group]")) {
      let any = false;
      for (const row of group.querySelectorAll("tbody tr")) {
        row.hidden = !row.textContent.toLowerCase().includes(q);
        if (!row.hidden) { any = true; shown++; }
      }
      group.hidden = !any;
    }
    document.getElementById("none").hidden = shown > 0;
  });
}

// The newest release, written into the site when it is published (.github/workflows/pages.yml). Without one the page links to the releases page.
const get = document.querySelector("[data-release]");
if (get) {
  fetch("release.json").then((r) => (r.ok ? r.json() : null)).then((r) => {
    if (!r || !/^\d+(\.\d+){1,3}$/.test(r.version)) return;
    const base = `https://github.com/rahee554/FluxBrowser/releases/download/v${r.version}/`;
    for (const a of document.querySelectorAll("a[data-file]")) a.href = base + a.dataset.file.replace("*", r.version);
    for (const e of document.querySelectorAll("[data-version]")) e.textContent = r.version;
  }).catch(() => {});
}
