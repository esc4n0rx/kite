<script lang="ts">
  import { flip } from "svelte/animate";
  import { prefersReducedMotion } from "svelte/motion";
  import { fly, slide } from "svelte/transition";
  import { SvelteSet } from "svelte/reactivity";
  import { invoke } from "@tauri-apps/api/core";
  import {
    Bookmark,
    ChevronRight,
    Folder,
    FolderOpen,
    Download,
    Globe,
    MoreHorizontal,
    History,
    PanelLeftClose,
    PanelLeftOpen,
    Plus,
    Settings,
    ShieldCheck,
    VenetianMask,
    Star,
    X,
  } from "@lucide/svelte";
  import type { Component } from "svelte";
  import { bookmarks, type BarEntry } from "$lib/bookmarks.svelte";
  import { downloads } from "$lib/downloads.svelte";
  import { sidebar } from "$lib/sidebar.svelte";
  import { SETTINGS_URL, tabs, type Tab } from "$lib/tabs.svelte";
  import { cn } from "$lib/utils";

  /** Pixels que o ponteiro precisa andar antes de um clique virar arraste. */
  const DRAG_THRESHOLD = 5;

  type Icon = Component<{ class?: string; strokeWidth?: number }>;

  let list: HTMLDivElement | undefined = $state();
  let dragging = $state<{ id: number; offset: number } | null>(null);

  let downloadsButton: HTMLButtonElement | undefined = $state();

  /** O popover (overlay) nasce ao lado do botão, com a borda de baixo alinhada a ele. */
  function openDownloadsPopover() {
    const box = downloadsButton?.getBoundingClientRect();
    if (!box) return;
    void invoke("downloads_popover", { x: box.right + 8, bottom: box.bottom });
  }

  /** Pastas da barra abertas (só na sessão; o gerenciador guarda a estrutura). */
  const openFolders = new SvelteSet<number>();

  function toggleFolder(id: number) {
    if (!openFolders.delete(id)) openFolders.add(id);
  }

  /** Mesmas ações dos atalhos de teclado. */
  const run = (id: string) => void invoke("run_action", { id });

  /** Duração das animações de abrir/fechar aba (zero para quem pediu menos movimento). */
  const motion = $derived(prefersReducedMotion.current ? 0 : 140);

  function oncontextmenu(event: MouseEvent, tab: Tab) {
    event.preventDefault();
    let { clientX: x, clientY: y } = event;
    // Pela tecla de menu / Shift+F10 não há ponteiro: abre junto da aba.
    if (x === 0 && y === 0) {
      const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
      [x, y] = [box.left + 24, box.bottom];
    }
    void invoke("tab_menu", { id: tab.id, x, y });
  }

  /** Teclado na lista de abas: Enter/Espaço ativa, setas andam, Delete fecha. */
  function ontabkeydown(event: KeyboardEvent, tab: Tab) {
    if (event.target !== event.currentTarget) return;
    const current = event.currentTarget as HTMLElement;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      void tabs.activate(tab.id);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next =
        event.key === "ArrowDown" ? current.nextElementSibling : current.previousElementSibling;
      (next as HTMLElement | null)?.focus();
    } else if (event.key === "Delete") {
      event.preventDefault();
      void tabs.close(tab.id);
    }
  }

  /** Aba em segundo plano congelada ou descartada: aparece esmaecida, com a explicação no tooltip. */
  const resting = (tab: Tab) => tab.state === "sleeping" || tab.state === "suspended";

  function tabHint(tab: Tab) {
    const base = tabLabel(tab);
    if (tab.state === "sleeping") return `${base} · em espera (retoma na hora)`;
    if (tab.state === "suspended") return `${base} · descartada (recarrega ao abrir)`;
    return base;
  }

  function tabLabel(tab: Tab) {
    if (tab.url === SETTINGS_URL) return "Configurações";
    if (tab.title) return tab.title;
    try {
      return tab.url ? new URL(tab.url).hostname : "Nova aba";
    } catch {
      return tab.url || "Nova aba";
    }
  }

  function onpointerdown(event: PointerEvent, tab: Tab) {
    if (event.button !== 0 || (event.target as Element).closest("[data-close]")) return;
    const el = event.currentTarget as HTMLElement;
    // Onde o ponteiro "agarrou" a aba; avança quando ela troca de lugar com uma vizinha.
    let origin = event.clientY;
    let moved = false;
    el.setPointerCapture(event.pointerId);
    void tabs.activate(tab.id);

    const onmove = (e: PointerEvent) => {
      if (!moved && Math.abs(e.clientY - origin) < DRAG_THRESHOLD) return;
      moved = true;
      // Troca de lugar quando o centro da aba arrastada passa pelo de uma vizinha.
      const slots = [...(list?.querySelectorAll<HTMLElement>("[data-tab]") ?? [])];
      const rect = el.getBoundingClientRect();
      const center = rect.top + rect.height / 2;
      const from = tabs.list.findIndex((t) => t.id === tab.id);
      const to = slots.findIndex((slot) => {
        const r = slot.getBoundingClientRect();
        return slot !== el && center > r.top && center < r.bottom;
      });
      if (to >= 0 && to !== from) {
        origin += slots[to].getBoundingClientRect().top - rect.top;
        tabs.move(tab.id, to);
      }
      dragging = { id: tab.id, offset: e.clientY - origin };
    };
    const end = () => {
      el.removeEventListener("pointermove", onmove);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
      dragging = null;
    };
    el.addEventListener("pointermove", onmove);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  }

  function onauxclick(event: MouseEvent, tab: Tab) {
    if (event.button === 1) {
      event.preventDefault();
      void tabs.close(tab.id);
    }
  }
</script>

<!--
  Sidebar à esquerda: 220px fixa ou 56px colapsada (só ícones). Larguras espelham
  `SIDEBAR_WIDTH` / `SIDEBAR_COLLAPSED_WIDTH` no Rust, que anima as páginas junto (mesma duração
  e curva). O layout é o mesmo nos dois modos: todo item é um ícone de 16px com 12px de recuo
  (centrado nos 56px) mais um rótulo que só esmaece; assim nada "pula" durante a animação.
-->
{#snippet label(text: string)}
  <span
    class={cn(
      "min-w-0 flex-1 truncate text-left whitespace-nowrap transition-opacity duration-150",
      sidebar.collapsed && "opacity-0",
    )}>{text}</span
  >
{/snippet}

{#snippet action(Icon: Icon, text: string, onclick?: () => void, disabled = false, hint?: string)}
  <button
    type="button"
    {onclick}
    {disabled}
    title={hint ?? text}
    aria-label={text}
    class="flex h-8 w-full shrink-0 items-center gap-2 overflow-hidden rounded-md px-3 text-body text-fg-2 focus-ring transition-colors hover:bg-control hover:text-fg disabled:pointer-events-none disabled:opacity-50"
  >
    <Icon class="size-4 shrink-0" strokeWidth={1.75} />
    {@render label(text)}
  </button>
{/snippet}

{#snippet heading(text: string)}
  <h2
    class={cn(
      "h-5 px-3 text-caption leading-5 font-medium whitespace-nowrap text-fg-3 transition-opacity duration-150",
      sidebar.collapsed && "opacity-0",
    )}
  >
    {text}
  </h2>
{/snippet}

{#snippet barEntry(entry: BarEntry, depth: number)}
  {#if entry.kind === "folder"}
    {@const open = openFolders.has(entry.id)}
    <button
      type="button"
      title={entry.name}
      aria-expanded={open}
      onclick={() => (sidebar.collapsed ? void bookmarks.openManager() : toggleFolder(entry.id))}
      style:padding-left={`${12 + depth * 14}px`}
      class="flex h-8 w-full shrink-0 items-center gap-2 overflow-hidden rounded-md pr-3 text-body text-fg-2 focus-ring transition-colors hover:bg-control hover:text-fg"
    >
      {#if open && !sidebar.collapsed}
        <FolderOpen class="size-4 shrink-0" strokeWidth={1.75} />
      {:else}
        <Folder class="size-4 shrink-0" strokeWidth={1.75} />
      {/if}
      {@render label(entry.name)}
      {#if !sidebar.collapsed}
        <ChevronRight
          class={cn("size-3 shrink-0 transition-transform", open && "rotate-90")}
          strokeWidth={2}
        />
      {/if}
    </button>
    {#if open && !sidebar.collapsed}
      {#each entry.entries as child (child.kind + child.id)}
        {@render barEntry(child, depth + 1)}
      {/each}
      {#if entry.entries.length === 0}
        <p class="px-3 py-1 text-caption text-fg-3" style:padding-left={`${26 + depth * 14}px`}>
          Pasta vazia
        </p>
      {/if}
    {/if}
  {:else}
    <div
      role="link"
      tabindex="0"
      title={entry.url}
      onclick={() => void bookmarks.open(entry.id)}
      onkeydown={(e) => e.key === "Enter" && void bookmarks.open(entry.id)}
      style:padding-left={`${12 + depth * 14}px`}
      class="group flex h-8 w-full shrink-0 items-center gap-2 overflow-hidden rounded-md pr-3 text-body text-fg-2 focus-ring transition-colors hover:bg-control hover:text-fg"
    >
      {#if entry.favicon}
        <img src={entry.favicon} alt="" class="size-4 shrink-0 rounded-xs" draggable="false" />
      {:else}
        <Star class="size-4 shrink-0 text-fg-3" strokeWidth={1.75} />
      {/if}
      {@render label(entry.title)}
      <button
        type="button"
        aria-label="Remover dos favoritos"
        title="Remover dos favoritos"
        tabindex={sidebar.collapsed ? -1 : 0}
        onclick={(e) => {
          e.stopPropagation();
          void bookmarks.remove(entry.id);
        }}
        class={cn(
          "flex size-4 shrink-0 items-center justify-center rounded-xs text-fg-2 transition-opacity hover:bg-control-hover hover:text-fg",
          sidebar.collapsed ? "pointer-events-none opacity-0" : "opacity-0 group-hover:opacity-100",
        )}
      >
        <X class="size-3" strokeWidth={2} />
      </button>
    </div>
  {/if}
{/snippet}

<aside
  class={cn(
    "wp-glass flex shrink-0 flex-col gap-3 overflow-hidden bg-sidebar px-2 pb-2 transition-[width] duration-200 ease-[cubic-bezier(0.215,0.61,0.355,1)]",
    sidebar.collapsed ? "w-[56px]" : "w-[220px]",
  )}
  aria-label="Barra lateral"
>
  {@render action(
    sidebar.collapsed ? PanelLeftOpen : PanelLeftClose,
    sidebar.collapsed ? "Fixar barra lateral" : "Recolher barra lateral",
    sidebar.toggle,
  )}

  <!-- Barra de favoritos (até 10 entradas, com pastas). Clicar no título abre o gerenciador. -->
  <section class="flex flex-col gap-0.5">
    <button
      type="button"
      onclick={() => void bookmarks.openManager()}
      title="Gerenciar favoritos (Ctrl+Shift+O)"
      aria-label="Gerenciar favoritos"
      class={cn(
        "group flex h-5 w-full items-center gap-1 rounded-sm px-3 text-left text-caption leading-5 font-medium whitespace-nowrap text-fg-3 transition-colors hover:text-fg",
        sidebar.collapsed && "pointer-events-none opacity-0",
      )}
    >
      <span>Favoritos</span>
      <ChevronRight class="size-3 opacity-0 transition-opacity group-hover:opacity-100" />
    </button>
    {#if bookmarks.entries.length === 0}
      {@render action(Bookmark, "Favoritos (Ctrl+D adiciona)", () => void bookmarks.openManager())}
    {:else}
      <div class="flex max-h-[34vh] flex-col gap-0.5 overflow-x-hidden overflow-y-auto">
        {#each bookmarks.entries as entry (entry.kind + entry.id)}
          {@render barEntry(entry, 0)}
        {/each}
        {#if bookmarks.hidden > 0}
          {@render action(
            MoreHorizontal,
            `Ver todos (+${bookmarks.hidden})`,
            () => void bookmarks.openManager(),
          )}
        {/if}
      </div>
    {/if}
  </section>

  <section class="flex min-h-0 flex-1 flex-col gap-0.5">
    {@render heading("Abas")}
    {@render action(Plus, "Nova aba", () => void tabs.create())}
    {@render action(
      VenetianMask,
      "Aba privada",
      () => void tabs.createPrivate(),
      false,
      "Nova aba privada (Ctrl+Shift+N)",
    )}
    <div
      bind:this={list}
      role="tablist"
      aria-orientation="vertical"
      class="flex min-h-0 flex-1 flex-col gap-0.5 overflow-x-hidden overflow-y-auto"
    >
      {#each tabs.list as tab (tab.id)}
        {@const active = tab.id === tabs.activeId}
        <div
          animate:flip={{ duration: motion }}
          in:fly={{ x: -12, duration: motion }}
          out:slide={{ duration: motion }}
          data-tab
          role="tab"
          tabindex="0"
          aria-selected={active}
          title={tabHint(tab)}
          onpointerdown={(e) => onpointerdown(e, tab)}
          onauxclick={(e) => onauxclick(e, tab)}
          onkeydown={(e) => ontabkeydown(e, tab)}
          oncontextmenu={(e) => oncontextmenu(e, tab)}
          style:transform={dragging?.id === tab.id ? `translateY(${dragging.offset}px)` : undefined}
          class={cn(
            "group relative flex h-8 w-full shrink-0 items-center gap-2 overflow-hidden rounded-md px-3 text-body focus-ring transition-colors",
            active ? "bg-control-hover text-fg" : "text-fg-2 hover:bg-control",
            tab.private && "shadow-[inset_2px_0_0_var(--color-private)]",
            resting(tab) && "opacity-55",
            dragging?.id === tab.id && "z-10 shadow-card",
          )}
        >
          {#if tab.private}
            <VenetianMask
              class="size-4 shrink-0 text-private"
              strokeWidth={1.75}
              aria-label="Aba privada"
            />
          {:else if tab.favicon}
            <img src={tab.favicon} alt="" class="size-4 shrink-0 rounded-xs" draggable="false" />
          {:else}
            <Globe class="size-4 shrink-0 text-fg-3" strokeWidth={1.75} />
          {/if}
          {@render label(tabLabel(tab))}
          <button
            type="button"
            data-close
            aria-label="Fechar aba"
            title="Fechar aba"
            tabindex={sidebar.collapsed ? -1 : 0}
            onclick={() => void tabs.close(tab.id)}
            class={cn(
              "flex size-4 shrink-0 items-center justify-center rounded-xs text-fg-2 transition-opacity hover:bg-control-hover hover:text-fg",
              sidebar.collapsed
                ? "pointer-events-none opacity-0"
                : active
                  ? "opacity-100"
                  : "opacity-0 group-hover:opacity-100",
            )}
          >
            <X class="size-3" strokeWidth={2} />
          </button>
        </div>
      {/each}
    </div>
  </section>

  <footer class="flex flex-col gap-0.5">
    {@render action(History, "Histórico", () => run("history"))}
    {@render action(
      ShieldCheck,
      "Privacidade",
      () => run("privacy"),
      false,
      "Privacidade e segurança (Ctrl+Shift+P)",
    )}
    {@render action(Settings, "Configurações", () => run("settings"))}
    <!-- Downloads: o botão mostra o andamento; o clique abre o popover (overlay) ao lado. -->
    <button
      bind:this={downloadsButton}
      type="button"
      onclick={openDownloadsPopover}
      title={downloads.active.length > 0
        ? `Downloads (${downloads.active.length} em andamento)`
        : "Downloads (Ctrl+J abre a página)"}
      aria-label="Downloads"
      class="relative flex h-8 w-full shrink-0 items-center gap-2 overflow-hidden rounded-md px-3 text-body text-fg-2 focus-ring transition-colors hover:bg-control hover:text-fg"
    >
      <span class="relative shrink-0">
        <Download class="size-4" strokeWidth={1.75} />
        {#if downloads.active.length > 0 && sidebar.collapsed}
          <span class="absolute -top-0.5 -right-0.5 size-2 rounded-full bg-accent"></span>
        {/if}
      </span>
      {@render label(
        downloads.active.length > 0 ? `Baixando (${downloads.active.length})` : "Downloads",
      )}
      {#if downloads.active.length > 0}
        <span class="absolute inset-x-3 bottom-0.5 h-0.5 overflow-hidden rounded-full bg-control">
          <span
            class={cn(
              "block h-full rounded-full bg-accent transition-[width] duration-300 ease-linear",
              downloads.progress === null && "loading-bar w-1/3",
            )}
            style:width={downloads.progress === null
              ? undefined
              : `${Math.round(downloads.progress * 100)}%`}
          ></span>
        </span>
      {/if}
    </button>
  </footer>
</aside>
