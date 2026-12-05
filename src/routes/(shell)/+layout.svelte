<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, type Snippet } from "svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Toolbar from "$lib/components/Toolbar.svelte";
  import Toaster from "$lib/components/Toaster.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import { bookmarks } from "$lib/bookmarks.svelte";
  import { downloads } from "$lib/downloads.svelte";
  import { nav } from "$lib/nav.svelte";
  import { notice } from "$lib/notice.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { tabs } from "$lib/tabs.svelte";
  import { wallpaper } from "$lib/wallpaper.svelte";
  import NewTab from "$lib/components/NewTab.svelte";
  import BookmarksBar from "$lib/components/BookmarksBar.svelte";
  import Settings from "$lib/components/Settings.svelte";
  import Onboarding from "$lib/components/Onboarding.svelte";
  import { appearance } from "$lib/appearance.svelte";
  import { comboFromEvent, shortcuts } from "$lib/shortcuts.svelte";
  import { sidebar } from "$lib/sidebar.svelte";
  import { view } from "$lib/view.svelte";
  import { windowState } from "$lib/windowState.svelte";

  let { children }: { children: Snippet } = $props();

  /** Primeira execução: o onboarding cobre a janela antes do navegador. */
  let onboarding = $state(false);

  /** Atalhos que o shell recebe quando é ele quem tem o foco (a página usa o gancho nativo). */
  function onkeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    const combo = comboFromEvent(event);
    if (!combo || !shortcuts.handles(combo)) return;
    event.preventDefault();
    void invoke("shortcut", {
      ctrl: event.ctrlKey,
      shift: event.shiftKey,
      alt: event.altKey,
      key: combo.slice(combo.lastIndexOf("+") + 1),
    });
  }

  /** Sem o menu nativo no chrome do Kite; nos campos de texto ele continua (copiar/colar). */
  function oncontextmenu(event: MouseEvent) {
    if (!(event.target as Element).closest("input, textarea")) event.preventDefault();
  }

  onMount(() => {
    // Dois quadros depois da montagem a UI já foi pintada: marca "janela utilizável" (medição).
    requestAnimationFrame(() => requestAnimationFrame(() => void invoke("shell_ready")));
    void wallpaper.load();
    void invoke<boolean>("onboarding_active").then((active) => (onboarding = active));
    const updates = import.meta.env.DEV
      ? undefined
      : setTimeout(() => {
          void invoke<{ version: string } | null>("update_check")
            .then((found) => {
              if (found) notice.show(`Kite ${found.version} disponível em Configurações → Sobre`);
            })
            .catch(() => undefined);
        }, 30_000);
    const stopWindow = windowState.watch();
    const stopTabs = tabs.watch();
    const stopBookmarks = bookmarks.watch();
    const stopDownloads = downloads.watch();
    const stopShortcuts = shortcuts.watch();
    const stopView = view.watch();
    let stopSidebar: (() => void) | undefined;
    let stopToast: (() => void) | undefined;
    let disposed = false;
    void listen<string>("notice", ({ payload }) => notice.show(payload)).then((stop) =>
      disposed ? stop() : (stopToast = stop),
    );
    void listen("toggle-sidebar", () => sidebar.toggle()).then((stop) =>
      disposed ? stop() : (stopSidebar = stop),
    );
    return () => {
      clearTimeout(updates);
      stopShortcuts();
      stopView();
      stopSidebar?.();
      stopWindow();
      stopTabs();
      stopBookmarks();
      stopDownloads();
      disposed = true;
      stopToast?.();
    };
  });
</script>

<svelte:window {onkeydown} {oncontextmenu} />

<div
  class="relative isolate flex h-full flex-col"
  inert={onboarding}
  data-wallpaper={wallpaper.active ? "" : undefined}
  style:--wp-blur="{wallpaper.info.blur}px"
>
  {#if wallpaper.info.url}
    <!-- Wallpaper: uma camada só, atrás da barra lateral (que o desfoca) e da tela inicial. -->
    <div
      aria-hidden="true"
      class="pointer-events-none absolute inset-0 -z-10 bg-cover bg-center"
      style:background-image={`url("${wallpaper.info.url}")`}
    >
      <div class="absolute inset-0 bg-(--wp-veil)" style:opacity={wallpaper.info.dim / 100}></div>
    </div>
  {/if}
  <!-- Aviso temporário na barra de título: o Toaster fica atrás das páginas, este não. -->
  {#if notice.message}
    <div
      role="status"
      class="pointer-events-none absolute top-1.5 right-3 z-50 max-w-60 truncate rounded-md px-3 py-1.5 text-body text-fg glass"
    >
      {notice.message}
    </div>
  {/if}
  {#if tabs.active?.private}
    <!-- `{#key}`: a animação recomeça a cada vez que se entra numa aba privada. -->
    {#key tabs.active.id}
      <div
        aria-hidden="true"
        class="private-sweep pointer-events-none absolute inset-x-0 top-0 z-40 h-0.5 bg-linear-to-r from-private/0 via-private to-private/0"
      ></div>
    {/key}
  {/if}
  <!-- Modo foco / tela cheia: o chrome só é escondido, para o estado dele não se perder. -->
  <div class={view.chromeHidden ? "hidden" : "contents"}>
    <TitleBar>
      <Toolbar />
    </TitleBar>
  </div>
  <div class="flex min-h-0 flex-1">
    <div class={view.chromeHidden ? "hidden" : "contents"}>
      <Sidebar />
    </div>
    <!-- A área à direita é das páginas (webviews do Rust); aqui só a barra de progresso. -->
    <main class="relative flex min-w-0 flex-1 flex-col">
      <div class="absolute inset-x-0 top-0 h-0.5 overflow-hidden" aria-hidden="true">
        {#if nav.loading}
          <div class="loading-bar absolute inset-y-0 w-1/3 rounded-full bg-accent"></div>
        {/if}
      </div>
      {#if appearance.info.bookmarks_bar && !view.chromeHidden}
        <BookmarksBar />
      {/if}
      <div class="relative min-h-0 flex-1">
        {#if tabs.showsNewTab}
          <NewTab />
        {:else if tabs.showsSettings}
          <Settings />
        {/if}
        {@render children()}
      </div>
    </main>
  </div>
</div>
{#if onboarding}
  <Onboarding ondone={() => (onboarding = false)} />
{/if}
<Toaster />
