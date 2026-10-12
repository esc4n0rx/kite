import { invoke } from "@tauri-apps/api/core";

const STORAGE_KEY = "kite.sidebar.collapsed";

/** Sidebar fixa (expandida) ou colapsada (só ícones). Preferência local até a T05 (SQLite). */
class Sidebar {
  collapsed = $state(false);

  /** Restaura a preferência e avisa o Rust (que ajusta o tamanho das páginas). */
  init() {
    try {
      this.collapsed = localStorage.getItem(STORAGE_KEY) === "1";
    } catch {
      // Sem storage (janela privada, bloqueio): fica expandida.
    }
    void invoke("set_sidebar_collapsed", { collapsed: this.collapsed, animate: false });
  }

  toggle = () => {
    this.collapsed = !this.collapsed;
    try {
      localStorage.setItem(STORAGE_KEY, this.collapsed ? "1" : "0");
    } catch {
      // Só não persiste.
    }
    void invoke("set_sidebar_collapsed", { collapsed: this.collapsed, animate: true });
  };
}

export const sidebar = new Sidebar();
