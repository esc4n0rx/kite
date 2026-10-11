export type ThemePreference = "system" | "dark" | "light";

const query = () => window.matchMedia("(prefers-color-scheme: light)");

function resolve(preference: ThemePreference): "dark" | "light" {
  if (preference === "system") return query().matches ? "light" : "dark";
  return preference;
}

/** Grava o tema no `<html>` (`data-theme`) e, em "system", acompanha mudanças do sistema. */
export function applyTheme(preference: ThemePreference = "system"): () => void {
  const root = document.documentElement;
  const set = () => {
    root.dataset.theme = resolve(preference);
  };
  set();
  if (preference !== "system") return () => undefined;
  const media = query();
  media.addEventListener("change", set);
  return () => {
    media.removeEventListener("change", set);
  };
}
