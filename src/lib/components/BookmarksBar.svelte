<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Folder, Star } from "@lucide/svelte";
  import { bookmarks } from "$lib/bookmarks.svelte";

  /** O menu da pasta nasce logo abaixo do botão. */
  function openFolder(event: MouseEvent, id: number) {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    void invoke("folder_menu", { id, x: box.left, y: box.bottom + 2 });
  }

  const item =
    "flex h-6 max-w-44 shrink-0 items-center gap-1.5 rounded-sm px-2 text-caption text-fg-2 focus-ring transition-colors hover:bg-control hover:text-fg";
</script>

<!-- Barra de favoritos (opcional). A altura espelha `BOOKMARKS_BAR_HEIGHT` no Rust. -->
<nav
  aria-label="Barra de favoritos"
  class="flex h-[32px] shrink-0 items-center gap-0.5 overflow-hidden border-b border-separator bg-window-solid px-2"
>
  {#each bookmarks.entries as entry (entry.kind + entry.id)}
    {#if entry.kind === "folder"}
      <button
        type="button"
        class={item}
        title={entry.name}
        aria-haspopup="menu"
        onclick={(e) => openFolder(e, entry.id)}
      >
        <Folder class="size-3.5 shrink-0" strokeWidth={1.75} />
        <span class="truncate">{entry.name}</span>
      </button>
    {:else}
      <button
        type="button"
        class={item}
        title={entry.url}
        onclick={() => void bookmarks.open(entry.id)}
      >
        {#if entry.favicon}
          <img src={entry.favicon} alt="" class="size-3.5 shrink-0 rounded-xs" draggable="false" />
        {:else}
          <Star class="size-3.5 shrink-0 text-fg-3" strokeWidth={1.75} />
        {/if}
        <span class="truncate">{entry.title}</span>
      </button>
    {/if}
  {:else}
    <span class="px-2 text-caption text-fg-3">Adicione favoritos com Ctrl+D</span>
  {/each}
</nav>
