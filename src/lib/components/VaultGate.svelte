<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { vault } from "$lib/vault.svelte";

  /** O que só aparece com o cofre aberto. */
  let { children }: { children: Snippet } = $props();

  let password = $state("");
  let repeat = $state("");
  let error = $state("");
  let busy = $state(false);

  onMount(() => vault.watch());

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = "";
    if (!vault.exists && password !== repeat) {
      error = "As senhas não são iguais";
      return;
    }
    busy = true;
    try {
      await vault.open(password);
      password = repeat = "";
    } catch (reason) {
      error = String(reason);
    } finally {
      busy = false;
    }
  }

  const field =
    "h-8 w-full rounded-md bg-control px-3 text-body text-fg focus-ring select-text placeholder:text-fg-3";
</script>

{#if vault.unlocked}
  {@render children()}
{:else}
  <form onsubmit={submit} class="flex max-w-sm flex-col gap-2">
    <p class="text-caption text-fg-2">
      {vault.exists
        ? "Digite a senha mestra para abrir o cofre."
        : "Crie a senha mestra do cofre (mínimo de 8 caracteres). Ela não fica gravada: se for esquecida, as senhas guardadas não podem ser recuperadas."}
    </p>
    <input
      type="password"
      bind:value={password}
      placeholder="Senha mestra"
      aria-label="Senha mestra"
      autocomplete="off"
      class={field}
    />
    {#if !vault.exists}
      <input
        type="password"
        bind:value={repeat}
        placeholder="Repita a senha mestra"
        aria-label="Repita a senha mestra"
        autocomplete="off"
        class={field}
      />
    {/if}
    {#if error}
      <p class="text-caption text-danger" role="alert">{error}</p>
    {/if}
    <Button type="submit" variant="primary" size="sm" disabled={busy || !password}>
      {busy ? "Aguarde…" : vault.exists ? "Abrir cofre" : "Criar cofre"}
    </Button>
  </form>
{/if}
