<script lang="ts">
  import "../app.css";
  import { onMount, type Snippet } from "svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Toolbar from "$lib/components/Toolbar.svelte";
  import Toaster from "$lib/components/Toaster.svelte";
  import { nav } from "$lib/nav.svelte";
  import { windowState } from "$lib/windowState.svelte";

  let { children }: { children: Snippet } = $props();

  onMount(() => {
    const stopWindow = windowState.watch();
    const stopNav = nav.watch();
    return () => {
      stopWindow();
      stopNav();
    };
  });
</script>

<div class="relative flex h-full flex-col">
  <TitleBar>
    <Toolbar />
  </TitleBar>
  <!-- Barra fina de progresso enquanto a página carrega. -->
  <div class="absolute inset-x-0 top-10.5 h-0.5 overflow-hidden" aria-hidden="true">
    {#if nav.loading}
      <div class="loading-bar absolute inset-y-0 w-1/3 rounded-full bg-accent"></div>
    {/if}
  </div>
  <main class="min-h-0 flex-1 overflow-auto">
    {@render children()}
  </main>
</div>
<Toaster />
