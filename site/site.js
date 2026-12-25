// The shortcut filter. Without scripts the field stays hidden and the whole list shows.
const filter = document.getElementById("filter");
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
