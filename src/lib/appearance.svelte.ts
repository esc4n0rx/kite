import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyTheme, type ThemePreference } from "$lib/theme";

export interface AppearanceInfo {
  theme: ThemePreference;
  /** Id da cor de destaque; vazio = padrão. */
  accent: string;
  bookmarks_bar: boolean;
}

export const ACCENTS = [
  { id: "", label: "Padrão" },
  { id: "blue", label: "Azul" },
  { id: "purple", label: "Roxo" },
  { id: "pink", label: "Rosa" },
  { id: "orange", label: "Laranja" },
  { id: "green", label: "Verde" },
];

/** Tema, cor de destaque e barra de favoritos; o Rust guarda e avisa as webviews do Kite. */
class Appearance {
  info = $state<AppearanceInfo>({ theme: "system", accent: "", bookmarks_bar: false });

  private stopTheme: (() => void) | undefined;

  async load() {
    try {
      this.apply(await invoke<AppearanceInfo>("appearance"));
    } catch (error) {
      console.warn("não consegui ler a aparência", error);
      this.apply(this.info);
    }
  }

  private apply(info: AppearanceInfo) {
    this.info = info;
    this.stopTheme?.();
    this.stopTheme = applyTheme(info.theme);
    document.documentElement.dataset.accent = info.accent;
  }

  watch(): () => void {
    let disposed = false;
    let stop: (() => void) | undefined;
    void listen<AppearanceInfo>("appearance-changed", ({ payload }) => this.apply(payload)).then(
      (unlisten) => (disposed ? unlisten() : (stop = unlisten)),
    );
    return () => {
      disposed = true;
      stop?.();
    };
  }

  set(change: Partial<AppearanceInfo>) {
    const next = { ...this.info, ...change };
    this.apply(next);
    void invoke("set_appearance", {
      theme: next.theme,
      accent: next.accent,
      bookmarksBar: next.bookmarks_bar,
    });
  }
}

export const appearance = new Appearance();
