import { invoke } from "@tauri-apps/api/core";

export interface WallpaperInfo {
  /** Endereço da imagem (protocolo interno, com token); `null` = sem wallpaper. */
  url: string | null;
  /** Escurecimento da imagem, 0–80 (%). */
  dim: number;
  /** Desfoque da barra lateral sobre o wallpaper, 0–60 (px). */
  blur: number;
}

/** Wallpaper da tela inicial. O Rust reduz e guarda a imagem; aqui só o estado e os comandos. */
class Wallpaper {
  info = $state<WallpaperInfo>({ url: null, dim: 35, blur: 24 });
  /** Escolhendo/processando uma imagem. */
  busy = $state(false);
  error = $state<string | null>(null);

  active = $derived(this.info.url !== null);

  private styleTimer: ReturnType<typeof setTimeout> | undefined;

  async load() {
    try {
      this.info = await invoke<WallpaperInfo>("wallpaper_info");
    } catch (error) {
      console.warn("não consegui ler o wallpaper", error);
    }
  }

  /** Abre o seletor de arquivos; cancelar não muda nada. */
  choose = async () => {
    this.busy = true;
    this.error = null;
    try {
      this.info = await invoke<WallpaperInfo>("wallpaper_choose");
    } catch (error) {
      this.error = String(error);
    } finally {
      this.busy = false;
    }
  };

  clear = async () => {
    this.error = null;
    try {
      this.info = await invoke<WallpaperInfo>("wallpaper_clear");
    } catch (error) {
      this.error = String(error);
    }
  };

  /** Ajuste ao vivo (sliders): atualiza na hora e grava depois que o usuário para de mexer. */
  setStyle(dim: number, blur: number) {
    this.info = { ...this.info, dim, blur };
    clearTimeout(this.styleTimer);
    this.styleTimer = setTimeout(() => {
      void invoke("set_wallpaper_style", { dim, blur }).catch((error: unknown) => {
        console.warn("não consegui gravar o estilo do wallpaper", error);
      });
    }, 250);
  }
}

export const wallpaper = new Wallpaper();
