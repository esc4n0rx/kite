<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { Maximize2, Minimize2, Minus, X } from "@lucide/svelte";
  import { windowState } from "$lib/windowState.svelte";
  import { cn } from "$lib/utils";

  interface Props {
    /** Título centralizado (opcional). */
    title?: string;
  }

  let { title }: Props = $props();

  const appWindow = getCurrentWindow();

  // Classes literais para o Tailwind encontrá-las. Inativa fica cinza; o hover no grupo devolve a cor.
  const lights = $derived([
    {
      label: "Fechar",
      color: "bg-traffic-close",
      hover: "group-hover:bg-traffic-close",
      Icon: X,
      action: () => void appWindow.close(),
    },
    {
      label: "Minimizar",
      color: "bg-traffic-minimize",
      hover: "group-hover:bg-traffic-minimize",
      Icon: Minus,
      action: () => void appWindow.minimize(),
    },
    {
      label: windowState.maximized ? "Restaurar" : "Maximizar",
      color: "bg-traffic-maximize",
      hover: "group-hover:bg-traffic-maximize",
      Icon: windowState.maximized ? Minimize2 : Maximize2,
      action: () => void appWindow.toggleMaximize(),
    },
  ]);
</script>

<!-- Barra de título de 44px: arrasta a janela, duplo clique maximiza/restaura, semáforo à esquerda. -->
<header
  data-tauri-drag-region
  ondblclick={() => void appWindow.toggleMaximize()}
  role="presentation"
  class="relative flex h-11 shrink-0 items-center px-4"
>
  <div class="group flex items-center gap-2">
    {#each lights as light (light.label)}
      <button
        type="button"
        aria-label={light.label}
        title={light.label}
        onclick={light.action}
        ondblclick={(e) => {
          e.stopPropagation();
        }}
        class={cn(
          "flex size-3 items-center justify-center rounded-full text-traffic-glyph focus-ring transition-colors [&_svg]:size-2 [&_svg]:stroke-3 [&_svg]:opacity-0 group-hover:[&_svg]:opacity-100",
          windowState.focused ? light.color : cn("bg-traffic-inactive", light.hover),
        )}
      >
        <light.Icon />
      </button>
    {/each}
  </div>
  {#if title}
    <span
      data-tauri-drag-region
      class="pointer-events-none absolute inset-x-0 text-center text-body font-medium text-fg-2"
    >
      {title}
    </span>
  {/if}
</header>
