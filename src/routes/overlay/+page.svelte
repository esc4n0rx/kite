<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { Clock, Globe, Layers, Search, Star } from "@lucide/svelte";
  import DownloadsPopover from "$lib/components/DownloadsPopover.svelte";
  import { downloads } from "$lib/downloads.svelte";
  import { cn } from "$lib/utils";

  interface Suggestion {
    kind: "navigate" | "search" | "tab" | "bookmark" | "history";
    title: string;
    detail: string;
  }
  interface PopupState {
    query: string;
    items: Suggestion[];
    selected: number;
  }

  const icons = {
    navigate: Globe,
    search: Search,
    tab: Layers,
    bookmark: Star,
    history: Clock,
  };

  let popup = $state<PopupState>({ query: "", items: [], selected: 0 });
  /** O que o overlay mostra: as sugestões do omnibox ou o popover de downloads. */
  let mode = $state<"omnibox" | "downloads">("omnibox");

  // Webview de overlay: só mostra a lista (o foco e o teclado ficam no campo do shell).
  onMount(() => {
    let disposed = false;
    const stops: (() => void)[] = [];
    const on = <T,>(event: string, handler: (payload: T) => void) =>
      void listen<T>(event, ({ payload }) => handler(payload)).then((unlisten) =>
        disposed ? unlisten() : stops.push(unlisten),
      );
    on<PopupState>("popup-state", (payload) => {
      mode = "omnibox";
      popup = payload;
    });
    on("popup-downloads", () => (mode = "downloads"));
    stops.push(downloads.watch());
    return () => {
      disposed = true;
      stops.forEach((s) => s());
    };
  });

  // O popover de downloads tem o foco: clicar em outro lugar (blur) ou apertar Esc o fecha.
  // (As sugestões do omnibox nunca têm o foco: quem escreve é o campo do shell.)
  function dismissDownloads() {
    if (mode === "downloads") void invoke("omnibox_dismiss");
  }

  // `pointerdown` e não `click`: o campo do shell perde o foco no mesmo instante.
  function accept(index: number) {
    void invoke("omnibox_accept", { query: popup.query, index });
  }
</script>

<svelte:window
  onblur={dismissDownloads}
  onkeydown={(e) => e.key === "Escape" && dismissDownloads()}
/>

{#if mode === "downloads"}
  <DownloadsPopover />
{:else}
  <!--
  Altura de cada item (40px) e margem (6px) espelham `ITEM_HEIGHT` / `PADDING` no Rust, que
  dimensiona esta webview. Opaco: no Windows a webview não tem transparência sobre as páginas.
-->
  <div
    id="omnibox-suggestions"
    role="listbox"
    class="box-border h-screen w-screen overflow-hidden bg-window-solid p-[6px] shadow-[inset_0_0_0_1px_var(--separator)]"
  >
    {#each popup.items as item, index (index)}
      {@const Icon = icons[item.kind]}
      {@const active = index === popup.selected}
      <div
        role="option"
        aria-selected={active}
        tabindex="-1"
        onpointerdown={(e) => {
          e.preventDefault();
          accept(index);
        }}
        class={cn(
          "flex h-[40px] items-center gap-3 rounded-md px-3 text-body",
          active ? "bg-accent text-on-accent" : "text-fg",
        )}
      >
        <Icon class="size-4 shrink-0 opacity-70" strokeWidth={1.75} />
        <span class="min-w-0 flex-1 truncate">
          {item.title}
          <span class={cn("ml-2 text-caption", active ? "opacity-70" : "text-fg-3")}
            >{item.detail}</span
          >
        </span>
      </div>
    {/each}
  </div>
{/if}
