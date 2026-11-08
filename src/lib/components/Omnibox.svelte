<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { Lock, LockOpen, ShieldAlert, Star, VenetianMask } from "@lucide/svelte";
  import { bookmarks } from "$lib/bookmarks.svelte";
  import { nav } from "$lib/nav.svelte";
  import { tabs } from "$lib/tabs.svelte";
  import { urlParts } from "$lib/url";
  import { cn } from "$lib/utils";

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
  /** Só páginas web viram favorito. */
  const starred = $derived(bookmarks.has(nav.url));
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

  /** Digitou o começo de um domínio já visitado: completa o resto, selecionado (Chrome-like). */
  async function autocomplete(typed: string) {
    if (!typed || /[\s/:?#]/.test(typed)) return;
    const host = await invoke<string | null>("omnibox_complete", { prefix: typed });
    if (!host || host.length <= typed.length) return;
    if (!host.toLowerCase().startsWith(typed.toLowerCase())) return;
    if (draft !== typed) return; // o usuário já digitou mais
    draft = typed + host.slice(typed.length);
    await tick();
    input?.setSelectionRange(typed.length, draft.length);
  }

  function oninput(event: Event & { currentTarget: HTMLInputElement }) {
    draft = event.currentTarget.value;
    selected = 0;
    // Só ao inserir texto: apagar (Backspace/Delete) não pode ressuscitar a sugestão.
    if ((event as unknown as InputEvent).inputType?.startsWith("insert")) void autocomplete(draft);
  }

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
    value={editing ? draft : pretty || nav.error ? "" : nav.url}
    {oninput}
    {onfocus}
    {onblur}
    {onkeydown}
    type="text"
    role="combobox"
    aria-expanded={editing && count > 0}
    aria-controls="omnibox-suggestions"
    aria-label="Endereço ou busca"
    placeholder={pretty || nav.error ? "" : "Buscar ou digitar endereço"}
    spellcheck="false"
    autocomplete="off"
    class={cn(
      "h-7 w-full rounded-md bg-control px-3 text-center text-body text-fg focus-ring transition-colors outline-none select-text placeholder:text-fg-3 hover:bg-control-hover focus:text-left",
      tabs.active?.private && "ring-1 ring-private/50",
    )}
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
        <span class="shrink-0 text-warning">Não seguro</span>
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
  {#if tabs.active?.private && !editing}
    {#key tabs.active.id}
      <span
        class="private-pop pointer-events-none absolute top-1/2 left-3 flex h-5 -translate-y-1/2 items-center gap-1 rounded-full bg-private/15 px-2 text-xs font-medium text-private"
        title="Aba privada: nada é salvo no histórico"
      >
        <VenetianMask class="size-3.5" strokeWidth={1.75} />
        Privada
      </span>
    {/key}
  {/if}
  {#if parts && !editing}
    <button
      type="button"
      aria-label={starred ? "Remover dos favoritos" : "Adicionar aos favoritos"}
      title={starred ? "Remover dos favoritos (Ctrl+D)" : "Adicionar aos favoritos (Ctrl+D)"}
      onclick={() => void bookmarks.toggle()}
      class="absolute inset-y-0 right-1 my-auto flex size-5 items-center justify-center rounded-xs text-fg-3 transition-colors hover:text-fg"
    >
      <Star class={cn("size-3.5", starred && "fill-current text-warning")} strokeWidth={1.75} />
    </button>
  {/if}
</div>
