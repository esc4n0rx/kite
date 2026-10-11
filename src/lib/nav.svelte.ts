import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface NavSnapshot {
  url: string;
  title: string;
  loading: boolean;
  can_go_back: boolean;
  can_go_forward: boolean;
  error: string | null;
}

/** Estado de navegação da página de conteúdo; o Rust é a fonte da verdade. */
class Nav {
  url = $state("");
  title = $state("");
  loading = $state(false);
  canGoBack = $state(false);
  canGoForward = $state(false);
  /** Título do erro quando a página falhou; `null` quando está tudo bem. */
  error = $state<string | null>(null);

  /** Lê o estado atual e passa a ouvir mudanças; devolve a função que para. */
  watch(): () => void {
    let disposed = false;
    let stop: (() => void) | undefined;

    void invoke<NavSnapshot>("nav_state").then((snapshot) => {
      if (!disposed) this.apply(snapshot);
    });
    void listen<NavSnapshot>("nav-changed", ({ payload }) => {
      this.apply(payload);
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stop = unlisten;
    });

    return () => {
      disposed = true;
      stop?.();
    };
  }

  private apply(snapshot: NavSnapshot) {
    this.url = snapshot.url;
    this.title = snapshot.title;
    this.loading = snapshot.loading;
    this.canGoBack = snapshot.can_go_back;
    this.canGoForward = snapshot.can_go_forward;
    this.error = snapshot.error;
  }

  navigate = (input: string) => invoke("navigate", { input });
  back = () => invoke("go_back");
  forward = () => invoke("go_forward");
  reload = () => invoke("reload");
  stop = () => invoke("stop");
}

export const nav = new Nav();
