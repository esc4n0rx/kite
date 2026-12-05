<script lang="ts">
  import { ACCENTS, appearance } from "$lib/appearance.svelte";
  import type { ThemePreference } from "$lib/theme";
  import { cn } from "$lib/utils";

  const themes: { id: ThemePreference; label: string }[] = [
    { id: "system", label: "Automático" },
    { id: "light", label: "Claro" },
    { id: "dark", label: "Escuro" },
  ];
</script>

<div class="flex items-center justify-between gap-4">
  <span>Tema</span>
  <div role="radiogroup" aria-label="Tema" class="flex gap-0.5 rounded-md bg-control p-0.5">
    {#each themes as theme (theme.id)}
      {@const selected = appearance.info.theme === theme.id}
      <button
        type="button"
        role="radio"
        aria-checked={selected}
        onclick={() => appearance.set({ theme: theme.id })}
        class={cn(
          "h-7 rounded-sm px-3 text-body focus-ring transition-colors",
          selected ? "bg-accent text-on-accent" : "text-fg-2 hover:text-fg",
        )}
      >
        {theme.label}
      </button>
    {/each}
  </div>
</div>

<div class="flex items-center justify-between gap-4">
  <span>Cor de destaque</span>
  <div role="radiogroup" aria-label="Cor de destaque" class="flex gap-2">
    {#each ACCENTS as accent (accent.id)}
      {@const selected = appearance.info.accent === accent.id}
      <button
        type="button"
        role="radio"
        aria-checked={selected}
        aria-label={accent.label}
        title={accent.label}
        data-swatch={accent.id}
        onclick={() => appearance.set({ accent: accent.id })}
        class={cn(
          "size-5 rounded-full ring-1 ring-separator focus-ring transition-transform",
          selected && "scale-125 ring-2 ring-fg",
        )}
      ></button>
    {/each}
  </div>
</div>
