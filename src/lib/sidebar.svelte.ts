import { invoke } from "@tauri-apps/api/core";

/** Sidebar fixa (expandida) ou colapsada (só ícones). O Rust guarda a preferência no SQLite. */
class Sidebar {
  collapsed = $state(false);

  /** Lê a preferência salva; chamado antes do primeiro render (a sidebar já nasce no estado certo). */
  async load() {
    try {
      this.collapsed = await invoke<boolean>("sidebar_collapsed");
    } catch (error) {
      console.warn("não consegui ler a preferência da sidebar", error);
    }
  }

  toggle = () => {
    this.collapsed = !this.collapsed;
    void invoke("set_sidebar_collapsed", { collapsed: this.collapsed, animate: true });
  };
}

export const sidebar = new Sidebar();
