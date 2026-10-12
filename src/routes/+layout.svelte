<script lang="ts">
  import "../app.css";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, type Snippet } from "svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Toolbar from "$lib/components/Toolbar.svelte";
  import Toaster from "$lib/components/Toaster.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import { nav } from "$lib/nav.svelte";
  import { sidebar } from "$lib/sidebar.svelte";
  import { tabs } from "$lib/tabs.svelte";
  import { windowState } from "$lib/windowState.svelte";

  let { children }: { children: Snippet } = $props();

  /** Atalhos que o shell recebe quando é ele quem tem o foco (a página usa o gancho nativo). */
  function onkeydown(event: KeyboardEvent) {
    if (!event.ctrlKey || event.altKey) return;
    const key = event.key.toLowerCase();
    if (!/^(t|w|l|tab|[1-9])$/.test(key) || (event.shiftKey && !/^(t|tab)$/.test(key))) return;
    event.preventDefault();
    void invoke("shortcut", {
      ctrl: event.ctrlKey,
      shift: event.shiftKey,
      alt: event.altKey,
      key,
    });
  }

  onMount(() => {
    sidebar.init();
    const stopWindow = windowState.watch();
    const stopTabs = tabs.watch();
    return () => {
      stopWindow();
      stopTabs();
    };
  });
</script>

<svelte:window {onkeydown} />

<div class="flex h-full flex-col">
  <TitleBar>
    <Toolbar />
  </TitleBar>
  <div class="flex min-h-0 flex-1">
    <Sidebar />
    <!-- A área à direita é das páginas (webviews do Rust); aqui só a barra de progresso. -->
    <main class="relative min-w-0 flex-1">
      <div class="absolute inset-x-0 top-0 h-0.5 overflow-hidden" aria-hidden="true">
        {#if nav.loading}
          <div class="loading-bar absolute inset-y-0 w-1/3 rounded-full bg-accent"></div>
        {/if}
      </div>
      {@render children()}
    </main>
  </div>
</div>
<Toaster />
