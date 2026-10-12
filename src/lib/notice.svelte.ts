/** Aviso curto e temporário (ex.: "Adicionado aos favoritos"), mostrado na barra de título. */
const VISIBLE_MS = 2800;

class Notice {
  message = $state<string | null>(null);
  private timer: ReturnType<typeof setTimeout> | undefined;

  show(message: string) {
    this.message = message;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => (this.message = null), VISIBLE_MS);
  }
}

export const notice = new Notice();
