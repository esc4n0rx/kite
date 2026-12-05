import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Shortcut {
  id: string;
  label: string;
  /** Texto canônico (`ctrl+shift+t`); vazio = sem atalho. */
  combo: string;
  default: string;
}

const NAMED: Record<string, string> = {
  arrowleft: "left",
  arrowright: "right",
  arrowup: "up",
  arrowdown: "down",
};

/** A tecla pressionada no mesmo formato do Rust; `null` se for só um modificador. */
export function comboFromEvent(event: KeyboardEvent): string | null {
  let key = event.key.toLowerCase();
  if (["control", "shift", "alt", "meta", "altgraph"].includes(key)) return null;
  // Com Shift os dígitos viram símbolos: usa a tecla física.
  const digit = /^Digit(\d)$/.exec(event.code);
  if (digit) key = digit[1];
  key = NAMED[key] ?? key;
  const parts = [event.ctrlKey && "ctrl", event.altKey && "alt", event.shiftKey && "shift", key];
  return parts.filter(Boolean).join("+");
}

const LABELS: Record<string, string> = {
  ctrl: "Ctrl",
  alt: "Alt",
  shift: "Shift",
  tab: "Tab",
  left: "←",
  right: "→",
  up: "↑",
  down: "↓",
};

/** `ctrl+shift+t` → `Ctrl+Shift+T`. */
export function formatCombo(combo: string): string {
  return combo
    .split("+")
    .map((part) => LABELS[part] ?? part.toUpperCase())
    .join("+");
}

/** Atalhos em vigor (o Rust é a fonte da verdade). */
class Shortcuts {
  list = $state<Shortcut[]>([]);

  watch(): () => void {
    let disposed = false;
    let stop: (() => void) | undefined;
    void listen<Shortcut[]>("shortcuts-changed", ({ payload }) => (this.list = payload)).then(
      (unlisten) => (disposed ? unlisten() : (stop = unlisten)),
    );
    void invoke<Shortcut[]>("shortcuts_list").then((list) => (this.list = list));
    return () => {
      disposed = true;
      stop?.();
    };
  }

  /** A combinação faz alguma coisa no Kite? (inclui `Ctrl+1…9`, que são fixos) */
  handles = (combo: string) =>
    /^ctrl\+[1-9]$/.test(combo) || this.list.some((item) => item.combo === combo);
}

export const shortcuts = new Shortcuts();
