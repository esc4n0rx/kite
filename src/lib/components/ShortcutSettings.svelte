<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import Button from "$lib/components/ui/Button.svelte";
  import { comboFromEvent, formatCombo, shortcuts, type Shortcut } from "$lib/shortcuts.svelte";
  import { cn } from "$lib/utils";

  /** Subseções; uma ação fora da lista cai na última. */
  const groups = [
    {
      label: "Abas",
      ids: ["new-tab", "new-private-tab", "close-tab", "reopen-tab", "next-tab", "previous-tab"],
    },
    { label: "Navegação", ids: ["palette", "focus-omnibox", "reload", "back", "forward"] },
    { label: "Janela", ids: ["sidebar", "bookmarks-bar", "focus-mode", "fullscreen"] },
    {
      label: "Páginas do Kite",
      ids: ["toggle-bookmark", "history", "bookmarks", "downloads", "privacy", "settings"],
    },
  ];

  const grouped = $derived(
    groups.map((group, index) => ({
      label: group.label,
      items: shortcuts.list.filter(
        (item) =>
          group.ids.includes(item.id) ||
          (index === groups.length - 1 && !groups.some((g) => g.ids.includes(item.id))),
      ),
    })),
  );

  /** Ação esperando a combinação nova. */
  let recording = $state<string | null>(null);
  let error = $state<{ id: string; message: string } | null>(null);

  async function save(id: string, combo: string | null) {
    error = null;
    try {
      await invoke("set_shortcut", { id, combo });
    } catch (reason) {
      error = { id, message: String(reason) };
    }
  }

  function onrecord(event: KeyboardEvent, item: Shortcut) {
    if (recording !== item.id) return;
    // Tab sozinho continua navegando (só vale como atalho junto de Ctrl).
    if (event.key === "Tab" && !event.ctrlKey) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      recording = null;
      return;
    }
    const combo = comboFromEvent(event);
    if (!combo) return;
    recording = null;
    void save(item.id, combo);
  }
</script>

<div class="flex items-start justify-between gap-4">
  <p class="text-caption text-fg-2">
    Clique no atalho e pressione a combinação nova. Esc cancela. Ctrl+1 a Ctrl+9 (ir para a aba) são
    fixos.
  </p>
  <Button size="sm" variant="ghost" onclick={() => void invoke("reset_shortcuts")}>
    Restaurar padrões
  </Button>
</div>

{#each grouped as group (group.label)}
  <section class="flex flex-col" aria-label={group.label}>
    <h3 class="text-subtitle font-medium">{group.label}</h3>
    <ul class="flex flex-col">
      {#each group.items as item (item.id)}
        <li class="flex flex-col gap-1 border-b border-separator py-1.5">
          <div class="flex items-center justify-between gap-3">
            <span class="min-w-0 flex-1 truncate">{item.label}</span>
            <button
              type="button"
              aria-label="Alterar o atalho de {item.label}"
              onclick={() => (recording = item.id)}
              onkeydown={(e) => onrecord(e, item)}
              onblur={() => recording === item.id && (recording = null)}
              class={cn(
                "h-7 min-w-36 rounded-md px-3 text-body tabular-nums focus-ring",
                recording === item.id ? "bg-accent text-on-accent" : "bg-control text-fg",
              )}
            >
              {recording === item.id
                ? "Pressione as teclas…"
                : item.combo
                  ? formatCombo(item.combo)
                  : "Sem atalho"}
            </button>
            <Button
              size="sm"
              variant="ghost"
              disabled={!item.combo}
              aria-label="Remover o atalho de {item.label}"
              onclick={() => void save(item.id, null)}
            >
              Limpar
            </Button>
          </div>
          {#if error?.id === item.id}
            <p class="text-caption text-danger" role="alert">{error.message}</p>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/each}
