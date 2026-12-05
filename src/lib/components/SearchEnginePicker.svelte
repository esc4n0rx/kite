<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { cn } from "$lib/utils";

  interface Engine {
    id: string;
    name: string;
    selected: boolean;
  }

  let engines = $state<Engine[]>([]);

  const load = async () => (engines = await invoke<Engine[]>("search_engines"));

  async function choose(id: string) {
    await invoke("set_search_engine", { id });
    await load();
  }

  onMount(() => void load());
</script>

<div role="radiogroup" aria-label="Buscador principal" class="flex flex-wrap gap-2">
  {#each engines as engine (engine.id)}
    <button
      type="button"
      role="radio"
      aria-checked={engine.selected}
      onclick={() => void choose(engine.id)}
      class={cn(
        "h-8 rounded-md px-3 text-body focus-ring transition-colors",
        engine.selected ? "bg-accent text-on-accent" : "bg-control text-fg hover:bg-control-hover",
      )}
    >
      {engine.name}
    </button>
  {/each}
</div>
