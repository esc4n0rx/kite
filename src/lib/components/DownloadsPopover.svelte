<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { File, FolderOpen, Pause, Play, Trash2, X } from "@lucide/svelte";
  import { describe, downloads, isActive, type Download } from "$lib/downloads.svelte";
  import { cn } from "$lib/utils";

  /** Quantos itens o popover mostra (o resto está na página de downloads). */
  const SHOWN = 8;

  let content: HTMLDivElement | undefined = $state();
  const items = $derived(downloads.list.slice(0, SHOWN));
  const hasFinished = $derived(downloads.list.some((d) => !isActive(d)));

  // O overlay é redimensionado pelo Rust: o conteúdo mede a própria altura e pede o ajuste.
  $effect(() => {
    void items;
    void downloads.list;
    if (!content) return;
    const height = content.scrollHeight;
    void invoke("downloads_popover_fit", { height });
  });

  const fraction = (d: Download) => (d.total ? Math.min(1, d.received / d.total) : null);
  const done = (d: Download) => d.state === "completed";
</script>

<!-- Popover de downloads (vive na webview de overlay, por cima das páginas). -->
<!--
  Superfície um pouco mais clara que a janela, com contorno: é opaca (uma janela filha do Windows
  não tem transparência) e sem isso se confundiria com a página atrás. Os cantos são recortados
  pelo Rust (`SetWindowRgn`).
-->
<div
  class="flex h-screen w-screen flex-col overflow-hidden bg-[color-mix(in_srgb,var(--bg-window-solid)_90%,white)] text-fg shadow-[inset_0_0_0_1px_var(--separator)]"
>
  <div class="flex min-h-0 flex-1 flex-col overflow-y-auto" bind:this={content}>
    <header class="flex shrink-0 items-center gap-2 px-4 pt-3 pb-2">
      <h2 class="flex-1 text-subtitle font-semibold">Downloads</h2>
      <button
        type="button"
        class="rounded-md px-2 py-1 text-caption text-fg-2 transition-colors hover:bg-control hover:text-fg"
        onclick={() => void downloads.openPage()}
      >
        Ver todos
      </button>
      <button
        type="button"
        disabled={!hasFinished}
        class="rounded-md px-2 py-1 text-caption text-fg-2 transition-colors hover:bg-control hover:text-fg disabled:opacity-40 disabled:hover:bg-transparent"
        onclick={() => void downloads.clearFinished()}
      >
        Limpar
      </button>
    </header>

    {#if items.length === 0}
      <p class="px-4 pt-2 pb-5 text-body text-fg-2">Nenhum download ainda.</p>
    {:else}
      <ul class="flex flex-col gap-0.5 px-2 pb-2">
        {#each items as d (d.id)}
          {@const progress = fraction(d)}
          <li
            class="group flex flex-col gap-1.5 rounded-md px-2 py-2 transition-colors hover:bg-control"
          >
            <div class="flex items-center gap-2.5">
              <File class="size-4 shrink-0 text-fg-3" strokeWidth={1.75} />
              <div class="flex min-w-0 flex-1 flex-col">
                <span class="truncate text-body font-medium" title={d.url}>{d.file_name}</span>
                <span
                  class={cn(
                    "truncate text-caption",
                    d.state === "failed" ? "text-danger" : "text-fg-2",
                  )}>{describe(d)}</span
                >
              </div>
              <div class="flex shrink-0 items-center gap-0.5">
                {#if d.state === "inprogress"}
                  {@render icon("Pausar", Pause, () => void downloads.pause(d.id))}
                {:else if d.state === "paused"}
                  {@render icon("Retomar", Play, () => void downloads.resume(d.id))}
                {/if}
                {#if isActive(d)}
                  {@render icon("Cancelar", X, () => void downloads.cancel(d.id))}
                {:else}
                  {#if done(d)}
                    {@render icon("Abrir", File, () => void downloads.open(d.id))}
                  {/if}
                  {@render icon("Mostrar na pasta", FolderOpen, () => void downloads.reveal(d.id))}
                  {@render icon("Remover da lista", Trash2, () => void downloads.remove(d.id))}
                {/if}
              </div>
            </div>
            {#if isActive(d)}
              <div class="h-1 overflow-hidden rounded-full bg-control" aria-hidden="true">
                <div
                  class={cn(
                    "h-full rounded-full bg-accent transition-[width] duration-300 ease-linear",
                    progress === null && "loading-bar w-1/3",
                  )}
                  style:width={progress === null ? undefined : `${Math.round(progress * 100)}%`}
                ></div>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</div>

{#snippet icon(label: string, Icon: typeof File, onclick: () => void)}
  <button
    type="button"
    {onclick}
    title={label}
    aria-label={label}
    class="flex size-6 items-center justify-center rounded-md text-fg-2 transition-colors hover:bg-control-hover hover:text-fg"
  >
    <Icon class="size-3.5" strokeWidth={1.75} />
  </button>
{/snippet}
