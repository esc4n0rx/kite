<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Globe, ImagePlus, Palette, Trash2 } from "@lucide/svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { nav } from "$lib/nav.svelte";
  import { wallpaper } from "$lib/wallpaper.svelte";
  import { cn } from "$lib/utils";

  interface TopSite {
    url: string;
    title: string;
    host: string;
    favicon: string | null;
  }

  let now = $state(new Date());
  let sites = $state<TopSite[]>([]);
  let panelOpen = $state(false);
  let corner: HTMLDivElement | undefined = $state();

  const time = $derived(now.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" }));
  const date = $derived.by(() => {
    const text = now.toLocaleDateString("pt-BR", {
      weekday: "long",
      day: "numeric",
      month: "long",
    });
    return text.charAt(0).toUpperCase() + text.slice(1);
  });

  onMount(() => {
    const tick = setInterval(() => (now = new Date()), 10_000);
    invoke<TopSite[]>("top_sites", { limit: 8 })
      .then((list) => (sites = list))
      .catch(() => undefined);
    return () => clearInterval(tick);
  });

  /** Sobre uma foto, o texto precisa de um halo para continuar legível. */
  const halo = $derived(wallpaper.active && "[text-shadow:0_1px_14px_var(--wp-halo)]");
</script>

<!--
  Tela inicial desenhada pelo shell (a webview da aba fica escondida): assim o wallpaper é uma
  camada só, atrás da barra lateral e daqui, e a barra lateral pode desfocá-lo.
-->
<svelte:window
  onpointerdown={(e) => {
    if (panelOpen && corner && !corner.contains(e.target as Node)) panelOpen = false;
  }}
/>

<section
  aria-label="Nova aba"
  class={cn(
    "absolute inset-0 flex flex-col items-center justify-center gap-2 select-none",
    !wallpaper.active && "bg-window-solid",
  )}
>
  <div
    class={cn("newtab-rise text-[72px] leading-none font-medium tracking-tight tabular-nums", halo)}
  >
    {time}
  </div>
  <div
    class={cn("newtab-rise text-subtitle", wallpaper.active ? "text-fg" : "text-fg-2", halo)}
    style:--delay="80ms"
  >
    {date}
  </div>

  {#if sites.length > 0}
    <ul class="mt-10 grid max-w-xl grid-cols-4 gap-3" aria-label="Sites mais visitados">
      {#each sites as site, index (site.host)}
        <li class="newtab-rise" style:--delay="{160 + index * 40}ms">
          <button
            type="button"
            onclick={() => void nav.navigate(site.url)}
            title={site.title ? `${site.title} — ${site.host}` : site.host}
            class="flex h-[88px] w-[112px] flex-col items-center justify-center gap-2 rounded-lg px-2 text-caption text-fg glass focus-ring transition-transform duration-150 hover:-translate-y-0.5"
          >
            {#if site.favicon}
              <img src={site.favicon} alt="" class="size-6 rounded-xs" draggable="false" />
            {:else}
              <Globe class="size-6 text-fg-3" strokeWidth={1.5} />
            {/if}
            <span class="w-full truncate text-center">{site.host}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  <div bind:this={corner} class="absolute right-4 bottom-4 flex flex-col items-end gap-2">
    {#if panelOpen}
      <div
        role="dialog"
        aria-label="Personalizar a tela inicial"
        tabindex="-1"
        onkeydown={(e) => e.key === "Escape" && (panelOpen = false)}
        class="flex w-72 flex-col gap-3 rounded-lg p-3 text-body text-fg glass"
      >
        <div class="flex gap-2">
          <Button size="sm" disabled={wallpaper.busy} onclick={() => void wallpaper.choose()}>
            <ImagePlus class="mr-1.5 size-3.5" strokeWidth={1.75} />
            {wallpaper.busy
              ? "Processando…"
              : wallpaper.active
                ? "Trocar imagem"
                : "Escolher imagem"}
          </Button>
          {#if wallpaper.active}
            <Button size="sm" variant="ghost" onclick={() => void wallpaper.clear()}>
              <Trash2 class="mr-1.5 size-3.5" strokeWidth={1.75} />
              Remover
            </Button>
          {/if}
        </div>

        {#if wallpaper.error}
          <p class="text-caption text-danger" role="alert">{wallpaper.error}</p>
        {/if}

        {#if wallpaper.active}
          <label class="flex flex-col gap-1 text-caption text-fg-2">
            <span class="flex justify-between"
              ><span>Suavizar imagem</span><span class="tabular-nums">{wallpaper.info.dim}%</span
              ></span
            >
            <input
              type="range"
              min="0"
              max="80"
              value={wallpaper.info.dim}
              oninput={(e) => wallpaper.setStyle(+e.currentTarget.value, wallpaper.info.blur)}
              class="accent-accent"
            />
          </label>
          <label class="flex flex-col gap-1 text-caption text-fg-2">
            <span class="flex justify-between"
              ><span>Desfoque da barra lateral</span><span class="tabular-nums"
                >{wallpaper.info.blur}px</span
              ></span
            >
            <input
              type="range"
              min="0"
              max="60"
              value={wallpaper.info.blur}
              oninput={(e) => wallpaper.setStyle(wallpaper.info.dim, +e.currentTarget.value)}
              class="accent-accent"
            />
          </label>
        {/if}
      </div>
    {/if}
    <button
      type="button"
      aria-label="Personalizar"
      aria-expanded={panelOpen}
      title="Personalizar a tela inicial"
      onclick={() => (panelOpen = !panelOpen)}
      class="flex size-8 items-center justify-center rounded-full text-fg-2 glass focus-ring transition-colors hover:text-fg"
    >
      <Palette class="size-4" strokeWidth={1.75} />
    </button>
  </div>
</section>
