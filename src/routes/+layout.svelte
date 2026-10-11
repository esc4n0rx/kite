<script lang="ts">
  import "../app.css";
  import { onMount, type Snippet } from "svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Toaster from "$lib/components/Toaster.svelte";
  import { windowState } from "$lib/windowState.svelte";

  let { children }: { children: Snippet } = $props();

  onMount(() => windowState.watch());
</script>

<div class="flex h-full flex-col">
  <TitleBar />
  <main class="min-h-0 flex-1 overflow-auto">
    {@render children()}
  </main>
</div>
<Toaster />
