import { invoke } from "@tauri-apps/api/core";
import { tabs } from "$lib/tabs.svelte";

/** Navegação da aba ativa: leitura vem do store de abas, comandos vão para o Rust. */
class Nav {
  url = $derived(tabs.active?.url ?? "");
  title = $derived(tabs.active?.title ?? "");
  loading = $derived(tabs.active?.loading ?? false);
  canGoBack = $derived(tabs.active?.can_go_back ?? false);
  canGoForward = $derived(tabs.active?.can_go_forward ?? false);
  blocked = $derived(tabs.active?.blocked ?? 0);
  error = $derived(tabs.active?.error ?? null);

  navigate = (input: string) => invoke("navigate", { input });
  back = () => invoke("go_back");
  forward = () => invoke("go_forward");
  reload = () => invoke("reload");
  stop = () => invoke("stop");
}

export const nav = new Nav();
