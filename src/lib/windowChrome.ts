import { invoke } from "@tauri-apps/api/core";

export interface WindowChrome {
  material: "mica" | "acrylic" | "solid";
  corners: "native" | "css" | "square";
}

/** Antes de saber como a janela foi pintada: fundo sólido e cantos pelo CSS. */
export const FALLBACK_CHROME: WindowChrome = { material: "solid", corners: "css" };

/** Grava o material e os cantos no `<html>`; `app.css` troca o fundo e o arredondamento. */
export function applyWindowChrome(
  chrome: WindowChrome,
  root: HTMLElement = document.documentElement,
): void {
  root.dataset.material = chrome.material;
  root.dataset.corners = chrome.corners;
}

/** Pede ao backend como a janela foi pintada, antes do primeiro render (evita piscar). */
export async function bootWindowChrome(): Promise<WindowChrome> {
  let chrome = FALLBACK_CHROME;
  try {
    chrome = await invoke<WindowChrome>("window_chrome");
  } catch (error) {
    console.warn("não consegui ler o material da janela", error);
  }
  applyWindowChrome(chrome);
  return chrome;
}
