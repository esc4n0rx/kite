<script lang="ts">
  import { flip } from "svelte/animate";
  import {
    Bookmark,
    Download,
    Globe,
    PanelLeftClose,
    PanelLeftOpen,
    Plus,
    Settings,
    X,
  } from "@lucide/svelte";
  import type { Component } from "svelte";
  import { sidebar } from "$lib/sidebar.svelte";
  import { tabs, type Tab } from "$lib/tabs.svelte";
  import { cn } from "$lib/utils";

  /** Pixels que o ponteiro precisa andar antes de um clique virar arraste. */
  const DRAG_THRESHOLD = 5;

  type Icon = Component<{ class?: string; strokeWidth?: number }>;

  let list: HTMLDivElement | undefined = $state();
  let dragging = $state<{ id: number; offset: number } | null>(null);

  function tabLabel(tab: Tab) {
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

{#snippet action(Icon: Icon, text: string, onclick?: () => void, disabled = false)}
  <button
    type="button"
    {onclick}
    {disabled}
    title={text}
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

<aside
  class={cn(
    "flex shrink-0 flex-col gap-3 overflow-hidden bg-sidebar px-2 pb-2 transition-[width] duration-200 ease-[cubic-bezier(0.215,0.61,0.355,1)]",
    sidebar.collapsed ? "w-[56px]" : "w-[220px]",
  )}
  aria-label="Barra lateral"
>
  {@render action(
    sidebar.collapsed ? PanelLeftOpen : PanelLeftClose,
    sidebar.collapsed ? "Fixar barra lateral" : "Recolher barra lateral",
    sidebar.toggle,
  )}

  <!-- Favoritos: a lista real chega com a persistência (T05). -->
  <section class="flex flex-col gap-0.5">
    {@render heading("Favoritos")}
    {@render action(Bookmark, "Favoritos (em breve)", undefined, true)}
  </section>

  <section class="flex min-h-0 flex-1 flex-col gap-0.5">
    {@render heading("Abas")}
    {@render action(Plus, "Nova aba", () => void tabs.create())}
    <div
      bind:this={list}
      role="tablist"
      aria-orientation="vertical"
      class="flex min-h-0 flex-1 flex-col gap-0.5 overflow-x-hidden overflow-y-auto"
    >
      {#each tabs.list as tab (tab.id)}
        {@const active = tab.id === tabs.activeId}
        <div
          animate:flip={{ duration: 160 }}
          data-tab
          role="tab"
          tabindex="0"
          aria-selected={active}
          title={tabLabel(tab)}
          onpointerdown={(e) => onpointerdown(e, tab)}
          onauxclick={(e) => onauxclick(e, tab)}
          onkeydown={(e) => (e.key === "Enter" || e.key === " ") && void tabs.activate(tab.id)}
          style:transform={dragging?.id === tab.id ? `translateY(${dragging.offset}px)` : undefined}
          class={cn(
            "group relative flex h-8 w-full shrink-0 items-center gap-2 overflow-hidden rounded-md px-3 text-body focus-ring transition-colors",
            active ? "bg-control-hover text-fg" : "text-fg-2 hover:bg-control",
            dragging?.id === tab.id && "z-10 shadow-card",
          )}
        >
          {#if tab.favicon}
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

  <!-- Atalhos: as páginas de configurações e downloads chegam nas T07/T11. -->
  <footer class="flex flex-col gap-0.5">
    {@render action(Settings, "Configurações (em breve)", undefined, true)}
    {@render action(Download, "Downloads (em breve)", undefined, true)}
  </footer>
</aside>
