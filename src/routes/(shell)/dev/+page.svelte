<script lang="ts">
  import { toast } from "svelte-sonner";
  import Button from "$lib/components/ui/Button.svelte";
  import Input from "$lib/components/ui/Input.svelte";
  import Toggle from "$lib/components/ui/Toggle.svelte";
  import { applyTheme } from "$lib/theme";

  let url = $state("");
  let light = $state(false);

  $effect(() => applyTheme(light ? "light" : "dark"));
</script>

<!-- Página de teste da T01: remover quando a UI real chegar (T02+). -->
<div class="mx-auto flex max-w-xl flex-col gap-6 p-8">
  <h1 class="text-title font-semibold">Kite</h1>

  <section class="flex flex-col gap-4 rounded-lg p-4 glass">
    <div class="flex flex-wrap gap-2">
      <Button variant="primary">Primário</Button>
      <Button>Secundário</Button>
      <Button variant="ghost">Ghost</Button>
      <Button variant="destructive">Excluir</Button>
    </div>
    <Input bind:value={url} placeholder="Buscar ou digitar endereço" />
    <div class="flex items-center justify-between text-body">
      Tema claro
      <Toggle label="Tema claro" bind:checked={light} />
    </div>
    <div class="flex gap-2">
      <Button onclick={() => toast.success("Tudo certo")}>Toast sucesso</Button>
      <Button onclick={() => toast.error("Algo falhou")}>Toast erro</Button>
    </div>
  </section>
</div>
