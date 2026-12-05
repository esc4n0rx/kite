<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { Clock, Globe, Layers, Search, Star } from "@lucide/svelte";
  import DownloadsPopover from "$lib/components/DownloadsPopover.svelte";
  import Menu, { type MenuItem } from "$lib/components/Menu.svelte";
  import Palette from "$lib/components/Palette.svelte";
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

  const BLUR_SETTLE_MS = 120;

  const icons = {
    navigate: Globe,
    search: Search,
    tab: Layers,
    bookmark: Star,
    history: Clock,
  };

  let popup = $state<PopupState>({ query: "", items: [], selected: 0 });
  /** O que o overlay mostra. */
  let mode = $state<"omnibox" | "downloads" | "menu" | "palette">("omnibox");
  let menu = $state<MenuItem[]>([]);
  /** Cada abertura da paleta começa limpa. */
  let opening = $state(0);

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
    on<MenuItem[]>("popup-menu", (items) => {
      menu = items;
      mode = "menu";
    });
    on("popup-palette", () => {
      opening += 1;
      mode = "palette";
    });
    stops.push(downloads.watch());
    return () => {
      disposed = true;
      stops.forEach((s) => s());
    };
  });

  // Downloads, menus e paleta têm o foco: clicar em outro lugar (blur) ou apertar Esc fecha.
  // (As sugestões do omnibox nunca têm o foco: quem escreve é o campo do shell.)
  function dismiss() {
    if (mode !== "omnibox") void invoke("overlay_dismiss");
  }

  // Ao reposicionar o overlay o WebView2 tira e devolve o foco em poucos milissegundos: só é
  // "clicou fora" se o foco continuar longe depois de um instante.
  function onblur() {
    setTimeout(() => {
      if (!document.hasFocus()) dismiss();
    }, BLUR_SETTLE_MS);
  }

  // `pointerdown` e não `click`: o campo do shell perde o foco no mesmo instante.
  function accept(index: number) {
    void invoke("omnibox_accept", { query: popup.query, index });
  }
</script>

<svelte:window
  {onblur}
  onkeydown={(e) => e.key === "Escape" && dismiss()}
  oncontextmenu={(e) => e.preventDefault()}
/>

{#if mode === "downloads"}
  <DownloadsPopover />
{:else if mode === "menu"}
  <Menu items={menu} />
{:else if mode === "palette"}
  {#key opening}
    <Palette />
  {/key}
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
