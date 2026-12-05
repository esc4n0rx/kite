import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Tab {
  id: number;
  url: string;
  title: string;
  favicon: string | null;
  /** `sleeping`: webview congelada; `suspended`: descartada (recarrega ao ativar). */
  state: "active" | "background" | "sleeping" | "suspended";
  loading: boolean;
  can_go_back: boolean;
  can_go_forward: boolean;
  /** Título do erro quando a página falhou; `null` quando está tudo bem. */
  error: string | null;
  /** Anúncios/rastreadores bloqueados na página atual. */
  blocked: number;
  /** Aba privada: sem histórico nem sessão salva. */
  private: boolean;
}

/** Página de configurações: como a tela inicial, é desenhada pelo shell. */
export const SETTINGS_URL = "kite://settings";

interface TabsSnapshot {
  tabs: Tab[];
  active: number | null;
}

/** Abas abertas; o Rust é a fonte da verdade e manda o estado completo a cada mudança. */
class Tabs {
  list = $state<Tab[]>([]);
  activeId = $state<number | null>(null);

  active = $derived(this.list.find((tab) => tab.id === this.activeId));

  /** A aba ativa está em branco: o shell desenha a tela inicial (a webview fica escondida). */
  showsNewTab = $derived(
    !!this.active && !this.active.private && !this.active.url && !this.active.error,
  );

  showsSettings = $derived(this.active?.url === SETTINGS_URL && !this.active.error);

  /** Lê o estado atual e passa a ouvir mudanças; devolve a função que para. */
  watch(): () => void {
    let disposed = false;
    const stops: (() => void)[] = [];

    void listen<TabsSnapshot>("tabs-changed", ({ payload }) => this.apply(payload)).then(
      (unlisten) => (disposed ? unlisten() : stops.push(unlisten)),
    );
    void invoke<TabsSnapshot>("tabs_state").then((snapshot) => {
      if (!disposed) this.apply(snapshot);
    });

    return () => {
      disposed = true;
      stops.forEach((stop) => stop());
    };
  }

  private apply(snapshot: TabsSnapshot) {
    this.list = snapshot.tabs;
    this.activeId = snapshot.active;
  }

  /** Reordena na hora (a animação não espera o Rust) e avisa o Rust. */
  move(id: number, to: number) {
    const from = this.list.findIndex((tab) => tab.id === id);
    if (from < 0 || from === to) return;
    const next = [...this.list];
    const [tab] = next.splice(from, 1);
    next.splice(to, 0, tab);
    this.list = next;
    void invoke("move_tab", { id, to });
  }

  create = (input?: string) => invoke("new_tab", { input: input ?? null });
  createPrivate = (input?: string) => invoke("new_private_tab", { input: input ?? null });
  close = (id: number) => invoke("close_tab", { id });
  activate = (id: number) => invoke("activate_tab", { id });
  duplicate = (id: number) => invoke("duplicate_tab", { id });
  reopen = () => invoke("reopen_closed_tab");
}

export const tabs = new Tabs();
