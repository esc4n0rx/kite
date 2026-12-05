<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import Button from "$lib/components/ui/Button.svelte";
  import VaultGate from "$lib/components/VaultGate.svelte";
  import { vault, type Login } from "$lib/vault.svelte";

  let filter = $state("");
  let revealed = $state<{ id: number; password: string } | null>(null);
  let form = $state<{ id: number; url: string; username: string; password: string } | null>(null);
  let confirming = $state<number | null>(null);
  let message = $state("");

  const shown = $derived(
    vault.logins.filter((l) =>
      `${l.site} ${l.url} ${l.username}`.toLowerCase().includes(filter.trim().toLowerCase()),
    ),
  );

  // Ao trancar, nada do que foi revelado ou digitado fica na tela.
  $effect(() => {
    if (!vault.unlocked) {
      revealed = null;
      form = null;
    }
  });

  async function guard(action: () => Promise<unknown>) {
    message = "";
    try {
      await action();
    } catch (reason) {
      message = String(reason);
      await vault.refresh();
    }
  }

  const toggleReveal = (login: Login) =>
    guard(async () => {
      revealed =
        revealed?.id === login.id
          ? null
          : { id: login.id, password: await invoke<string>("vault_reveal", { id: login.id }) };
    });

  const copy = (login: Login) =>
    guard(async () => {
      await invoke("vault_copy", { id: login.id });
      message = "Senha copiada. A área de transferência é limpa em 30 s.";
    });

  const edit = (login: Login) =>
    guard(async () => {
      const password = await invoke<string>("vault_reveal", { id: login.id });
      form = { id: login.id, url: login.url, username: login.username, password };
    });

  const remove = (id: number) =>
    guard(async () => {
      await invoke("vault_delete", { id });
      confirming = null;
      await vault.refresh();
    });

  function save(event: SubmitEvent) {
    event.preventDefault();
    void guard(async () => {
      await invoke("vault_save", { ...form });
      form = null;
      await vault.refresh();
    });
  }

  const field =
    "h-8 w-full rounded-md bg-control px-3 text-body text-fg focus-ring select-text placeholder:text-fg-3";
</script>

<VaultGate>
  <div class="flex flex-col gap-3">
    <div class="flex gap-2">
      <input
        type="search"
        bind:value={filter}
        placeholder="Buscar senhas"
        aria-label="Buscar senhas"
        class={field}
      />
      <Button size="sm" onclick={() => (form = { id: 0, url: "", username: "", password: "" })}>
        Adicionar
      </Button>
      <Button size="sm" variant="ghost" onclick={() => void vault.lock()}>Trancar</Button>
    </div>

    {#if form}
      <form onsubmit={save} class="flex flex-col gap-2 rounded-lg bg-control p-3">
        <input
          bind:value={form.url}
          placeholder="Site (https://…)"
          aria-label="Site"
          class={field}
        />
        <input
          bind:value={form.username}
          placeholder="Usuário ou e-mail"
          aria-label="Usuário"
          autocomplete="off"
          class={field}
        />
        <input
          type="password"
          bind:value={form.password}
          placeholder="Senha"
          aria-label="Senha"
          autocomplete="new-password"
          class={field}
        />
        <div class="flex justify-end gap-2">
          <Button size="sm" variant="ghost" onclick={() => (form = null)}>Cancelar</Button>
          <Button size="sm" variant="primary" type="submit">Salvar</Button>
        </div>
      </form>
    {/if}

    {#if message}
      <p class="text-caption text-fg-2" role="status">{message}</p>
    {/if}

    <ul class="flex flex-col">
      {#each shown as login (login.id)}
        <li class="flex items-center gap-2 border-b border-separator py-2">
          <div class="min-w-0 flex-1">
            <div class="truncate">{login.site}</div>
            <div class="truncate text-caption text-fg-2 select-text">
              {login.username || "sem usuário"}
              {#if revealed?.id === login.id}
                · <span class="font-mono">{revealed.password}</span>
              {/if}
            </div>
          </div>
          <Button size="sm" variant="ghost" onclick={() => void toggleReveal(login)}>
            {revealed?.id === login.id ? "Ocultar" : "Ver"}
          </Button>
          <Button size="sm" variant="ghost" onclick={() => void copy(login)}>Copiar</Button>
          <Button size="sm" variant="ghost" onclick={() => void edit(login)}>Editar</Button>
          {#if confirming === login.id}
            <Button size="sm" variant="destructive" onclick={() => void remove(login.id)}>
              Confirmar
            </Button>
          {:else}
            <Button size="sm" variant="ghost" onclick={() => (confirming = login.id)}>
              Excluir
            </Button>
          {/if}
        </li>
      {:else}
        <li class="py-3 text-caption text-fg-2">
          {filter ? "Nada encontrado" : "Nenhuma senha guardada"}
        </li>
      {/each}
    </ul>
    <p class="text-caption text-fg-3">
      O cofre tranca após 5 minutos sem uso. O Kite ainda não preenche senhas nas páginas: use
      Copiar.
    </p>
  </div>
</VaultGate>
