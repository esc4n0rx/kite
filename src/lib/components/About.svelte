<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Button from "$lib/components/ui/Button.svelte";

  interface Available {
    version: string;
    notes: string;
  }

  let info = $state({ version: "", engine: "" });
  let available = $state<Available | null>(null);
  let message = $state("");
  let busy = $state(false);

  onMount(() => {
    void invoke<typeof info>("about").then((value) => (info = value));
  });

  async function check() {
    busy = true;
    message = "";
    try {
      available = await invoke<Available | null>("update_check");
      if (!available) message = "Você está na versão mais recente.";
    } catch (reason) {
      message = String(reason);
    } finally {
      busy = false;
    }
  }

  async function install() {
    busy = true;
    message = "Baixando… o Kite vai fechar e reabrir.";
    try {
      await invoke("update_install");
    } catch (reason) {
      message = String(reason);
      busy = false;
    }
  }
</script>

<div class="flex flex-col gap-2">
  <h3 class="text-subtitle font-medium">Versão</h3>
  <p class="text-caption text-fg-2 select-text">
    Kite {info.version} · motor WebView2 {info.engine}
  </p>
</div>

<div class="flex flex-col gap-2">
  <h3 class="text-subtitle font-medium">Atualizações</h3>
  <p class="text-caption text-fg-2">
    O Kite só instala versões assinadas. O motor WebView2 é atualizado pelo Windows.
  </p>
  <div class="flex gap-2">
    <Button size="sm" disabled={busy} onclick={() => void check()}>Procurar atualizações</Button>
    {#if available}
      <Button size="sm" variant="primary" disabled={busy} onclick={() => void install()}>
        Instalar a versão {available.version}
      </Button>
    {/if}
  </div>
  {#if available?.notes}
    <p class="text-caption whitespace-pre-line text-fg-2 select-text">{available.notes}</p>
  {/if}
  {#if message}
    <p class="text-caption text-fg-2" role="status">{message}</p>
  {/if}
</div>
