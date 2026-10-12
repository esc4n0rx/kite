<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { ArrowLeft, ArrowRight, RotateCw, X } from "@lucide/svelte";
  import IconButton from "$lib/components/ui/IconButton.svelte";
  import { nav } from "$lib/nav.svelte";
  import { tabs } from "$lib/tabs.svelte";

  let draft = $state("");
  let editing = $state(false);
  let input: HTMLInputElement | undefined = $state();

  // Fora de edição o campo espelha a URL da página.
  const shown = $derived(editing ? draft : nav.url);

  function onsubmit(event: SubmitEvent) {
    event.preventDefault();
    const text = draft.trim();
    if (text) void nav.navigate(text);
    input?.blur();
  }

  function onfocus() {
    draft = nav.url;
    editing = true;
    queueMicrotask(() => input?.select());
  }

  // Ctrl+L (vindo do Rust quando a página tem o foco).
  onMount(() => {
    const unlisten = listen("focus-omnibox", () => input?.focus());
    return () => void unlisten.then((stop) => stop());
  });

  // Aba nova (sem endereço): o cursor já cai no omnibox.
  $effect(() => {
    if (tabs.activeId !== null && !nav.url && !nav.error) input?.focus();
  });

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") input?.blur();
  }
</script>

<!-- Navegação + omnibox, na linha do semáforo. Os botões ficam fora da região de arrasto. -->
<div data-tauri-drag-region class="flex h-full min-w-0 flex-1 items-center gap-1 pr-4 pl-3">
  <IconButton label="Voltar" size="sm" disabled={!nav.canGoBack} onclick={() => void nav.back()}>
    <ArrowLeft strokeWidth={1.75} />
  </IconButton>
  <IconButton
    label="Avançar"
    size="sm"
    disabled={!nav.canGoForward}
    onclick={() => void nav.forward()}
  >
    <ArrowRight strokeWidth={1.75} />
  </IconButton>
  {#if nav.loading}
    <IconButton label="Parar" size="sm" onclick={() => void nav.stop()}>
      <X strokeWidth={1.75} />
    </IconButton>
  {:else}
    <IconButton label="Recarregar" size="sm" onclick={() => void nav.reload()}>
      <RotateCw strokeWidth={1.75} />
    </IconButton>
  {/if}

  <form {onsubmit} data-tauri-drag-region class="mx-auto w-full max-w-xl pl-2">
    <input
      bind:this={input}
      value={shown}
      oninput={(e) => (draft = e.currentTarget.value)}
      {onfocus}
      onblur={() => (editing = false)}
      {onkeydown}
      type="text"
      aria-label="Endereço ou busca"
      placeholder="Buscar ou digitar endereço"
      spellcheck="false"
      autocomplete="off"
      class="h-7 w-full rounded-md bg-control px-3 text-center text-body text-fg focus-ring transition-colors outline-none select-text placeholder:text-fg-3 hover:bg-control-hover focus:text-left"
    />
  </form>
</div>
