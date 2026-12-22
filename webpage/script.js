const system = matchMedia("(prefers-color-scheme: dark)");
let preference;
try {
  preference = localStorage.getItem("theme");
} catch {
  /* Storage can be disabled. */
}

function renderTheme() {
  const theme = preference || (system.matches ? "dark" : "light");
  document.documentElement.dataset.theme = theme;
  document.querySelectorAll("[data-theme-switch]").forEach((button) => {
    button.setAttribute("aria-checked", String(theme === "dark"));
  });
}

renderTheme();
system.addEventListener("change", renderTheme);
document.addEventListener("DOMContentLoaded", () => {
  renderTheme();
  document.querySelectorAll("[data-theme-switch]").forEach((button) => {
    button.addEventListener("click", () => {
      preference =
        document.documentElement.dataset.theme === "dark" ? "light" : "dark";
      renderTheme();
      try {
        localStorage.setItem("theme", preference);
      } catch {
        /* Keep the selection for this page. */
      }
    });
  });
});
