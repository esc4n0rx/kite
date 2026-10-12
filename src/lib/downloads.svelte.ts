import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { formatBytes, formatDuration } from "$lib/format";

export interface Download {
  id: number;
  url: string;
  file_name: string;
  path: string;
  total: number | null;
  received: number;
  state: "inprogress" | "paused" | "completed" | "cancelled" | "failed";
  error: string | null;
  mime: string;
  started_at: number;
  finished_at: number | null;
  speed: number;
  eta_secs: number | null;
}

/** Baixando ou pausado (ainda ocupa a aba). */
export const isActive = (d: Download) => d.state === "inprogress" || d.state === "paused";

/** Linha de detalhe de um download: tamanho, velocidade, tempo restante ou desfecho. */
export function describe(d: Download): string {
  const size = d.total
    ? `${formatBytes(d.received)} de ${formatBytes(d.total)}`
    : formatBytes(d.received);
  switch (d.state) {
    case "inprogress": {
      const parts = [size];
      if (d.speed > 0) parts.push(`${formatBytes(d.speed)}/s`);
      if (d.eta_secs != null) parts.push(`${formatDuration(d.eta_secs)} restantes`);
      return parts.join(" · ");
    }
    case "paused":
      return `Pausado · ${size}`;
    case "completed":
      return `Concluído · ${formatBytes(d.total ?? d.received)}`;
    case "cancelled":
      return "Cancelado";
    default:
      return d.error ?? "Falhou";
  }
}

/** Downloads (ativos e histórico); o Rust é a fonte da verdade e avisa a cada mudança. */
class Downloads {
  list = $state<Download[]>([]);

  active = $derived(this.list.filter(isActive));

  /** Progresso agregado (0..1) dos ativos de tamanho conhecido; `null` se não há como calcular. */
  progress = $derived.by(() => {
    const known = this.active.filter((d) => d.total);
    const total = known.reduce((sum, d) => sum + (d.total ?? 0), 0);
    if (total === 0) return null;
    return Math.min(1, known.reduce((sum, d) => sum + d.received, 0) / total);
  });

  /** Lê a lista e passa a ouvir mudanças; devolve a função que para. */
  watch(): () => void {
    let disposed = false;
    const stops: (() => void)[] = [];

    void listen<Download[]>("downloads-changed", ({ payload }) => (this.list = payload)).then(
      (unlisten) => (disposed ? unlisten() : stops.push(unlisten)),
    );
    void invoke<Download[]>("downloads_list").then((list) => {
      if (!disposed) this.list = list;
    });

    return () => {
      disposed = true;
      stops.forEach((stop) => stop());
    };
  }

  pause = (id: number) => invoke("download_pause", { id });
  resume = (id: number) => invoke("download_resume", { id });
  cancel = (id: number) => invoke("download_cancel", { id });
  open = (id: number) => invoke("download_open", { id });
  reveal = (id: number) => invoke("download_reveal", { id });
  remove = (id: number) => invoke("download_remove", { id });
  clearFinished = () => invoke("downloads_clear_finished");
  /** Abre (ou ativa) a página completa; mesmo caminho do `Ctrl+J`. */
  openPage = () => invoke("shortcut", { ctrl: true, shift: false, alt: false, key: "j" });
}

export const downloads = new Downloads();
