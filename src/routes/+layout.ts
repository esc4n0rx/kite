import { applyTheme } from "$lib/theme";
import { sidebar } from "$lib/sidebar.svelte";
import { bootWindowChrome } from "$lib/windowChrome";

// Tauri não tem servidor Node para SSR: SPA estática (adapter-static com fallback).
export const ssr = false;

/** Antes do primeiro render: tema e material da janela, para a UI não piscar. */
export const load = async () => {
  applyTheme("system");
  await Promise.all([bootWindowChrome(), sidebar.load()]);
};
