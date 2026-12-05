<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Button from "$lib/components/ui/Button.svelte";
  import VaultGate from "$lib/components/VaultGate.svelte";
  import { vault } from "$lib/vault.svelte";

  interface Source {
    id: string;
    browser: string;
    profile: string;
  }

  let sources = $state<Source[] | null>(null);
  let selected = $state("");
  let wantBookmarks = $state(true);
  let wantHistory = $state(true);
  let busy = $state(false);
  let result = $state("");
  let passwords = $state(false);
  let csvResult = $state("");
  let csvPending = $state(false);

  onMount(() => {
    void invoke<Source[]>("import_sources").then((list) => {
      sources = list;
      selected = list[0]?.id ?? "";
    });
  });

  async function run() {
    busy = true;
    result = "";
    try {
      const report = await invoke<{ bookmarks: number; history: number }>("import_browser", {
        id: selected,
        bookmarks: wantBookmarks,
        history: wantHistory,
      });
      result = `Importado: ${report.bookmarks} favoritos novos e ${report.history} endereços do histórico.`;
    } catch (reason) {
      result = String(reason);
    } finally {
      busy = false;
    }
  }

  async function importCsv() {
    csvResult = "";
    try {
      const report = await invoke<{ added: number; updated: number } | null>("vault_import_csv");
      if (!report) return;
      csvResult = `${report.added} senhas novas e ${report.updated} atualizadas.`;
      csvPending = true;
      await vault.refresh();
    } catch (reason) {
      csvResult = String(reason);
    }
  }

  async function removeCsv() {
    try {
      await invoke("vault_remove_csv");
      csvResult = "Arquivo CSV apagado.";
      csvPending = false;
    } catch (reason) {
      csvResult = String(reason);
    }
  }
</script>

<div class="flex flex-col gap-5">
  <div class="flex flex-col gap-2">
    <h3 class="text-subtitle font-medium">Favoritos e histórico</h3>
    {#if sources === null}
      <p class="text-caption text-fg-2">Procurando navegadores…</p>
    {:else if sources.length === 0}
      <p class="text-caption text-fg-2">Nenhum Chrome, Edge, Brave ou Firefox encontrado.</p>
    {:else}
      <select
        bind:value={selected}
        aria-label="Navegador e perfil"
        class="h-8 w-full max-w-sm rounded-md bg-window-solid px-2 text-body text-fg ring-1 ring-separator focus-ring"
      >
        {#each sources as source (source.id)}
          <option value={source.id}>{source.browser} — {source.profile}</option>
        {/each}
      </select>
      <label class="flex items-center gap-2">
        <input type="checkbox" bind:checked={wantBookmarks} class="accent-accent" /> Favoritos
      </label>
      <label class="flex items-center gap-2">
        <input type="checkbox" bind:checked={wantHistory} class="accent-accent" /> Histórico
      </label>
      <div>
        <Button
          size="sm"
          disabled={busy || (!wantBookmarks && !wantHistory)}
          onclick={() => void run()}
        >
          {busy ? "Importando…" : "Importar"}
        </Button>
      </div>
      {#if result}
        <p class="text-caption text-fg-2" role="status">{result}</p>
      {/if}
    {/if}
  </div>

  <div class="flex flex-col gap-2">
    <h3 class="text-subtitle font-medium">Senhas</h3>
    <p class="text-caption text-fg-2">
      Exporte as senhas no outro navegador (Chrome/Edge: Senhas → Exportar; Firefox: Senhas → menu →
      Exportar) e escolha o arquivo CSV aqui. O Kite não lê o banco de senhas dos outros
      navegadores. Cookies e logins abertos não são importados.
    </p>
    {#if passwords}
      <VaultGate>
        <div class="flex flex-wrap items-center gap-2">
          <Button size="sm" onclick={() => void importCsv()}>Escolher arquivo CSV</Button>
          {#if csvPending}
            <Button size="sm" variant="destructive" onclick={() => void removeCsv()}>
              Apagar o CSV (tem as senhas em texto puro)
            </Button>
          {/if}
        </div>
      </VaultGate>
      {#if csvResult}
        <p class="text-caption text-fg-2" role="status">{csvResult}</p>
      {/if}
    {:else}
      <div><Button size="sm" onclick={() => (passwords = true)}>Importar senhas</Button></div>
    {/if}
  </div>
</div>
