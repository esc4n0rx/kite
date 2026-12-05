<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import ImportPanel from "$lib/components/ImportPanel.svelte";
  import SearchEnginePicker from "$lib/components/SearchEnginePicker.svelte";
  import ThemePicker from "$lib/components/ThemePicker.svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import { cn } from "$lib/utils";

  let { ondone }: { ondone: () => void } = $props();

  const steps = [
    { title: "Boas-vindas ao Kite", text: "Um navegador leve. Vamos ajustar três coisas." },
    { title: "Escolha o buscador principal", text: "Usado na barra de endereço e no Ctrl+K." },
    { title: "Deixe com a sua cara", text: "Tema e cor de destaque." },
    { title: "Traga seus dados", text: "Favoritos, histórico e senhas de outro navegador." },
  ];
  let step = $state(0);

  async function finish() {
    await invoke("onboarding_finish");
    ondone();
  }
</script>

<!-- Tela cheia por cima do navegador; a barra de título mantém arrastar, minimizar e fechar. -->
<div
  role="dialog"
  aria-modal="true"
  aria-labelledby="onboarding-title"
  class="fixed inset-0 z-50 flex flex-col bg-window-solid"
>
  <TitleBar />
  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="mx-auto flex min-h-full max-w-xl flex-col justify-center gap-8 px-6 py-8">
      {#key step}
        <div class="newtab-rise flex flex-col items-center gap-6 text-center">
          {#if step === 0}
            <img src="/kite.png" alt="" class="size-32" draggable="false" />
          {/if}
          <div class="flex flex-col gap-2">
            <h1 id="onboarding-title" class="text-hero font-semibold">{steps[step].title}</h1>
            <p class="text-subtitle text-fg-2">{steps[step].text}</p>
          </div>
          {#if step === 1}
            <SearchEnginePicker />
          {:else if step === 2}
            <div class="flex w-full max-w-md flex-col gap-4 text-left">
              <ThemePicker />
            </div>
          {:else if step === 3}
            <div class="w-full max-w-md text-left">
              <ImportPanel />
            </div>
          {/if}
        </div>
      {/key}

      <div class="flex flex-col items-center gap-4">
        <div class="flex gap-2">
          {#if step > 0}
            <Button size="lg" onclick={() => (step -= 1)}>Voltar</Button>
          {/if}
          {#if step < steps.length - 1}
            <Button size="lg" variant="primary" onclick={() => (step += 1)}>
              {step === 0 ? "Começar" : "Continuar"}
            </Button>
          {:else}
            <Button size="lg" variant="primary" onclick={() => void finish()}>
              Começar a navegar
            </Button>
          {/if}
        </div>
        <div class="flex gap-1.5" aria-label="Passo {step + 1} de {steps.length}" role="img">
          {#each steps as item, index (item.title)}
            <span
              class={cn(
                "h-1.5 rounded-full transition-all",
                index === step ? "w-5 bg-accent" : "w-1.5 bg-control-hover",
              )}
            ></span>
          {/each}
        </div>
        <Button size="sm" variant="ghost" onclick={() => void finish()}>Pular</Button>
      </div>
    </div>
  </div>
</div>
