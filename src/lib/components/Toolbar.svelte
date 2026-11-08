<script lang="ts">
  import { ArrowLeft, ArrowRight, RotateCw, ShieldCheck, X } from "@lucide/svelte";
  import Omnibox from "$lib/components/Omnibox.svelte";
  import IconButton from "$lib/components/ui/IconButton.svelte";
  import { nav } from "$lib/nav.svelte";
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

  <Omnibox />
  {#if nav.blocked > 0}
    <span
      class="text-muted-foreground flex shrink-0 items-center gap-1 text-xs tabular-nums"
      title="{nav.blocked} anúncios/rastreadores bloqueados nesta página"
    >
      <ShieldCheck class="size-3.5" strokeWidth={1.75} />
      {nav.blocked}
    </span>
  {/if}
</div>
