import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface ViewInfo {
  chrome_hidden: boolean;
}

/** Modo foco e tela cheia: o chrome do shell some e a página ocupa a janela. */
class View {
  chromeHidden = $state(false);

  watch(): () => void {
    let disposed = false;
    let stop: (() => void) | undefined;
    const apply = (info: ViewInfo) => (this.chromeHidden = info.chrome_hidden);
    void listen<ViewInfo>("view-changed", ({ payload }) => apply(payload)).then((unlisten) =>
      disposed ? unlisten() : (stop = unlisten),
    );
    void invoke<ViewInfo>("view_state").then(apply);
    return () => {
      disposed = true;
      stop?.();
    };
  }
}

export const view = new View();
