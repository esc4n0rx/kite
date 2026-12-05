<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Import, Info, Keyboard, KeyRound, Palette, Search, ShieldCheck } from "@lucide/svelte";
  import About from "$lib/components/About.svelte";
  import ImportPanel from "$lib/components/ImportPanel.svelte";
  import Passwords from "$lib/components/Passwords.svelte";
  import SearchEnginePicker from "$lib/components/SearchEnginePicker.svelte";
  import ShortcutSettings from "$lib/components/ShortcutSettings.svelte";
  import ThemePicker from "$lib/components/ThemePicker.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import Toggle from "$lib/components/ui/Toggle.svelte";
  import { appearance } from "$lib/appearance.svelte";
  import { cn } from "$lib/utils";

  const sections = [
    { id: "search", label: "Busca", Icon: Search },
    { id: "appearance", label: "Aparência", Icon: Palette },
    { id: "passwords", label: "Senhas", Icon: KeyRound },
    { id: "import", label: "Importar dados", Icon: Import },
    { id: "shortcuts", label: "Atalhos", Icon: Keyboard },
    { id: "privacy", label: "Privacidade", Icon: ShieldCheck },
    { id: "about", label: "Sobre", Icon: Info },
  ];

  let current = $state("search");
  const title = $derived(sections.find((s) => s.id === current)?.label);

  const run = (id: string) => void invoke("run_action", { id });

  let smartscreen = $state(true);
  void invoke<boolean>("smartscreen_enabled").then((on) => (smartscreen = on));

  function toggleSmartscreen() {
    smartscreen = !smartscreen;
    void invoke("set_smartscreen", { enabled: smartscreen });
  }
</script>

<div class="absolute inset-0 flex bg-window-solid">
  <nav
    aria-label="Seções das configurações"
    class="flex w-48 shrink-0 flex-col gap-0.5 border-r border-separator p-3"
  >
    <h1 class="px-2 pb-3 text-subtitle font-semibold">Configurações</h1>
    {#each sections as section (section.id)}
      {@const active = current === section.id}
      <button
        type="button"
        aria-current={active ? "page" : undefined}
        onclick={() => (current = section.id)}
        class={cn(
          "flex h-8 items-center gap-2 rounded-md px-2 text-left text-body focus-ring transition-colors",
          active ? "bg-accent text-on-accent" : "text-fg-2 hover:bg-control hover:text-fg",
        )}
      >
        <section.Icon class="size-4 shrink-0" strokeWidth={1.75} />
        <span class="truncate">{section.label}</span>
      </button>
    {/each}
  </nav>

  <section aria-label={title} class="min-w-0 flex-1 overflow-y-auto">
    <div class="mx-auto flex max-w-2xl flex-col gap-6 px-6 py-8">
      <h2 class="text-hero font-semibold">{title}</h2>

      {#if current === "search"}
        <div class="flex flex-col gap-2">
          <h3 class="text-subtitle font-medium">Buscador principal</h3>
          <p class="text-caption text-fg-2">
            Usado na barra de endereço e na paleta de comandos (Ctrl+K).
          </p>
          <SearchEnginePicker />
        </div>
      {:else if current === "appearance"}
        <div class="flex flex-col gap-3">
          <h3 class="text-subtitle font-medium">Tema e cores</h3>
          <ThemePicker />
        </div>
        <div class="flex flex-col gap-3">
          <h3 class="text-subtitle font-medium">Janela</h3>
          <div class="flex items-center justify-between gap-4">
            <span>Barra de favoritos</span>
            <Toggle
              label="Barra de favoritos"
              checked={appearance.info.bookmarks_bar}
              onclick={() => appearance.set({ bookmarks_bar: !appearance.info.bookmarks_bar })}
            />
          </div>
          <p class="text-caption text-fg-2">
            O wallpaper é escolhido no botão de paleta da tela de nova aba.
          </p>
        </div>
      {:else if current === "passwords"}
        <p class="text-caption text-fg-2">
          Cofre cifrado do Kite: só abre com a sua senha mestra e nesta conta do Windows.
        </p>
        <Passwords />
      {:else if current === "import"}
        <ImportPanel />
      {:else if current === "shortcuts"}
        <ShortcutSettings />
      {:else if current === "about"}
        <About />
      {:else}
        <div class="flex flex-col gap-2">
          <div class="flex items-center justify-between gap-4">
            <h3 class="text-subtitle font-medium">Proteção contra sites perigosos</h3>
            <Toggle
              label="Proteção contra sites perigosos"
              checked={smartscreen}
              onclick={toggleSmartscreen}
            />
          </div>
          <p class="text-caption text-fg-2">
            Usa o Microsoft Defender SmartScreen para avisar sobre phishing, malware e downloads
            suspeitos. Para isso, endereços e informações dos arquivos baixados são consultados na
            Microsoft.
          </p>
        </div>
        <div class="flex flex-col gap-2">
          <h3 class="text-subtitle font-medium">Privacidade e segurança</h3>
          <p class="text-caption text-fg-2">
            Bloqueio de anúncios, HTTPS e limpeza de dados ficam na página de privacidade.
          </p>
          <div><Button size="sm" onclick={() => run("privacy")}>Abrir privacidade</Button></div>
        </div>
        <div class="flex flex-col gap-2">
          <h3 class="text-subtitle font-medium">Dados de navegação</h3>
          <div class="flex gap-2">
            <Button size="sm" onclick={() => run("history")}>Histórico</Button>
            <Button size="sm" onclick={() => run("downloads")}>Downloads</Button>
          </div>
        </div>
      {/if}
    </div>
  </section>
</div>
