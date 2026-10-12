<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { Lock, LockOpen, ShieldAlert } from "@lucide/svelte";
  import { nav } from "$lib/nav.svelte";
  import { tabs } from "$lib/tabs.svelte";
  import { urlParts } from "$lib/url";

  /** Espaço entre o campo e o dropdown. */
  const GAP = 6;
  /** Tempo para um clique no dropdown (outra webview) chegar antes de o campo perder o foco. */
  const BLUR_GRACE_MS = 200;

  let draft = $state("");
  let editing = $state(false);
  let selected = $state(0);
  let count = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let blurTimer: ReturnType<typeof setTimeout> | undefined;

  const parts = $derived(urlParts(nav.url));
  /** Fora de edição, o campo mostra o domínio destacado em vez do texto cru. */
  const pretty = $derived(!editing && parts !== null && !nav.error);

  // Cada mudança de texto/seleção recalcula o dropdown no Rust (que posiciona o overlay).
  $effect(() => {
    if (!editing) return;
    const query = draft;
    const index = selected;
    if (!query.trim()) {
      count = 0;
      void invoke("omnibox_dismiss");
      return;
    }
    const box = input?.getBoundingClientRect();
    if (!box) return;
    void invoke<number>("omnibox_update", {
      query,
      selected: index,
      anchor: { x: box.left, y: box.bottom + GAP, width: box.width },
    }).then((n) => (count = n));
  });

  function onfocus() {
    clearTimeout(blurTimer);
    draft = nav.url;
    selected = 0;
    editing = true;
    queueMicrotask(() => input?.select());
  }

  function onblur() {
    // Dá tempo ao clique no dropdown; depois fecha.
    blurTimer = setTimeout(() => {
      editing = false;
      void invoke("omnibox_dismiss");
    }, BLUR_GRACE_MS);
  }

  function leave() {
    clearTimeout(blurTimer);
    editing = false;
    input?.blur();
  }

  function onkeydown(event: KeyboardEvent) {
    switch (event.key) {
      case "Escape":
        event.preventDefault();
        draft = nav.url;
        void invoke("omnibox_dismiss");
        leave();
        break;
      case "ArrowDown":
      case "ArrowUp":
        if (count === 0) return;
        event.preventDefault();
        selected = (selected + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
        break;
      case "Enter":
        event.preventDefault();
        if (draft.trim()) void invoke("omnibox_accept", { query: draft, index: selected });
        leave();
        break;
    }
  }

  onMount(() => {
    const stops: (() => void)[] = [];
    let disposed = false;
    const on = (event: string, handler: () => void) =>
      void listen(event, handler).then((stop) => (disposed ? stop() : stops.push(stop)));
    on("focus-omnibox", () => input?.focus()); // Ctrl+L / Ctrl+K com a página em foco
    on("omnibox-closed", leave); // clique em um item do dropdown
    return () => {
      disposed = true;
      stops.forEach((stop) => stop());
      clearTimeout(blurTimer);
    };
  });

  // Aba nova (sem endereço): o cursor já cai no omnibox.
  $effect(() => {
    if (tabs.activeId !== null && !nav.url && !nav.error) input?.focus();
  });
</script>

<div data-tauri-drag-region class="relative mx-auto w-full max-w-xl pl-2">
  <input
    bind:this={input}
    value={editing ? draft : pretty ? "" : nav.url}
    oninput={(e) => {
      draft = e.currentTarget.value;
      selected = 0;
    }}
    {onfocus}
    {onblur}
    {onkeydown}
    type="text"
    role="combobox"
    aria-expanded={editing && count > 0}
    aria-controls="omnibox-suggestions"
    aria-label="Endereço ou busca"
    placeholder={pretty ? "" : "Buscar ou digitar endereço"}
    spellcheck="false"
    autocomplete="off"
    class="h-7 w-full rounded-md bg-control px-3 text-center text-body text-fg focus-ring transition-colors outline-none select-text placeholder:text-fg-3 hover:bg-control-hover focus:text-left"
  />
  {#if pretty && parts}
    <!-- Domínio em destaque + cadeado; clicar passa para o campo (que mostra a URL completa). -->
    <div
      class="pointer-events-none absolute inset-y-0 right-0 left-2 flex items-center justify-center gap-1.5 px-3 text-body"
    >
      {#if parts.security === "secure"}
        <Lock class="size-3 shrink-0 text-fg-3" strokeWidth={2} aria-label="Conexão segura" />
      {:else}
        <LockOpen class="size-3 shrink-0 text-warning" strokeWidth={2} aria-label="Não seguro" />
      {/if}
      <span class="truncate">
        <span class="font-medium text-fg">{parts.host}</span><span class="text-fg-3"
          >{parts.rest}</span
        >
      </span>
    </div>
  {:else if nav.error && !editing}
    <div
      class="pointer-events-none absolute inset-y-0 right-0 left-2 flex items-center justify-center gap-1.5 px-3 text-body text-danger"
    >
      <ShieldAlert class="size-3.5 shrink-0" strokeWidth={2} />
      <span class="truncate">{nav.error}</span>
    </div>
  {/if}
</div>
