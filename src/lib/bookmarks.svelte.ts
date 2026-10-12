import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type BarEntry =
  | {
      kind: "bookmark";
      id: number;
      url: string;
      title: string;
      /** `data:` URI do ícone em cache, se houver. */
      favicon: string | null;
    }
  | { kind: "folder"; id: number; name: string; entries: BarEntry[] };

interface BarState {
  entries: BarEntry[];
  /** Entradas da raiz que não couberam na barra (só aparecem no gerenciador). */
  hidden: number;
  /** Todas as URLs favoritas, em qualquer pasta (para a estrela do omnibox). */
  urls: string[];
}

/** Barra de favoritos da sidebar; o Rust é a fonte da verdade e avisa a cada mudança. */
class Bookmarks {
  entries = $state<BarEntry[]>([]);
  hidden = $state(0);
  private urls = $state<string[]>([]);

  /** Lê o estado e passa a ouvir mudanças; devolve a função que para. */
  watch(): () => void {
    let disposed = false;
    const stops: (() => void)[] = [];

    void listen<BarState>("bookmarks-changed", ({ payload }) => this.apply(payload)).then(
      (unlisten) => (disposed ? unlisten() : stops.push(unlisten)),
    );
    void invoke<BarState>("bookmarks_bar").then((state) => {
      if (!disposed) this.apply(state);
    });

    return () => {
      disposed = true;
      stops.forEach((stop) => stop());
    };
  }

  private apply(state: BarState) {
    this.entries = state.entries;
    this.hidden = state.hidden;
    this.urls = state.urls;
  }

  has = (url: string) => this.urls.includes(url);

  /** Alterna o favorito da aba ativa (`Ctrl+D`). */
  toggle = () => invoke<boolean>("bookmark_toggle");
  remove = (id: number) => invoke("bookmark_remove", { id });
  open = (id: number) => invoke("bookmark_open", { id });
  /** Abre (ou ativa) a página de gerenciamento; mesmo caminho do `Ctrl+Shift+O`. */
  openManager = () => invoke("shortcut", { ctrl: true, shift: true, alt: false, key: "o" });
}

export const bookmarks = new Bookmarks();
