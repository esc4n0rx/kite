import { getCurrentWindow } from "@tauri-apps/api/window";

/**
 * Foco e maximização da janela. Também grava `data-maximized` no `<html>`, para o CSS tirar o
 * arredondamento quando a janela ocupa a tela toda.
 */
class WindowState {
  focused = $state(true);
  maximized = $state(false);

  /** Começa a observar a janela; devolve a função que para. */
  watch(): () => void {
    const appWindow = getCurrentWindow();
    let disposed = false;
    const unlisten: (() => void)[] = [];

    const syncMaximized = () => {
      appWindow
        .isMaximized()
        .then((value) => {
          if (disposed) return;
          this.maximized = value;
          document.documentElement.dataset.maximized = String(value);
        })
        .catch(() => undefined);
    };

    const subscribe = (pending: Promise<() => void>) => {
      pending
        .then((stop) => {
          if (disposed) stop();
          else unlisten.push(stop);
        })
        .catch(() => undefined);
    };

    syncMaximized();
    subscribe(appWindow.onResized(syncMaximized));
    subscribe(
      appWindow.onFocusChanged(({ payload }) => {
        this.focused = payload;
      }),
    );

    return () => {
      disposed = true;
      unlisten.forEach((stop) => {
        stop();
      });
    };
  }
}

export const windowState = new WindowState();
