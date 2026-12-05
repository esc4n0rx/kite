<script lang="ts">
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Clock, Command, Layers, Search, Star } from "@lucide/svelte";
  import { formatCombo } from "$lib/shortcuts.svelte";
  import { cn } from "$lib/utils";

  interface PaletteItem {
    kind: "action" | "tab" | "bookmark" | "history" | "search";
    title: string;
    detail: string;
    combo: string;
    target: string;
  }

  const icons = { action: Command, tab: Layers, bookmark: Star, history: Clock, search: Search };

  let query = $state("");
  let items = $state<PaletteItem[]>([]);
  let selected = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();
  let latest = 0;

  async function search() {
    const request = ++latest;
    const found = await invoke<PaletteItem[]>("palette_search", { query });
    if (request !== latest) return; // chegou depois de uma consulta mais nova
    items = found;
    selected = 0;
  }

  $effect(() => {
    void query;
    void search();
  });

  $effect(() => input?.focus());

  function run(item: PaletteItem | undefined) {
    if (item) void invoke("palette_run", { kind: item.kind, target: item.target });
  }

  async function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (items.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : items.length - 1;
      selected = (selected + step) % items.length;
      await tick();
      list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      event.preventDefault();
      run(items[selected]);
    }
  }
</script>

<div
  class="box-border flex h-screen w-screen flex-col bg-window-solid shadow-[inset_0_0_0_1px_var(--separator)]"
>
  <div class="popover-in flex min-h-0 flex-1 flex-col p-[6px]">
    <input
      bind:this={input}
      bind:value={query}
      {onkeydown}
      type="text"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-activedescendant="palette-{selected}"
      aria-label="Paleta de comandos"
      placeholder="Buscar na web, abas, favoritos, histórico e ações"
      spellcheck="false"
      autocomplete="off"
      class="h-10 w-full shrink-0 border-b border-separator bg-transparent px-3 text-subtitle text-fg outline-none select-text placeholder:text-fg-3"
    />
    <div
      id="palette-list"
      bind:this={list}
      role="listbox"
      class="min-h-0 flex-1 overflow-y-auto pt-1"
    >
      {#each items as item, index (index)}
        {@const Icon = icons[item.kind]}
        {@const active = index === selected}
        <div
          id="palette-{index}"
          role="option"
          aria-selected={active}
          tabindex="-1"
          onpointermove={() => (selected = index)}
          onpointerdown={(e) => {
            e.preventDefault();
            run(item);
          }}
          class={cn(
            "flex h-9 items-center gap-3 rounded-md px-3 text-body",
            active ? "bg-accent text-on-accent" : "text-fg",
          )}
        >
          <Icon class="size-4 shrink-0 opacity-70" strokeWidth={1.75} />
          <span class="min-w-0 flex-1 truncate">
            {item.title}
            <span class="ml-2 text-caption opacity-60">{item.detail}</span>
          </span>
          {#if item.combo}
            <span class="shrink-0 text-caption opacity-60">{formatCombo(item.combo)}</span>
          {/if}
        </div>
      {:else}
        <p class="px-3 py-4 text-body text-fg-3">Nada encontrado</p>
      {/each}
    </div>
  </div>
</div>
