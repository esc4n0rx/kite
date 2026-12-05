<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Check } from "@lucide/svelte";
  import { cn } from "$lib/utils";

  export interface MenuItem {
    id: number;
    label: string;
    shortcut: string;
    enabled: boolean;
    checked: boolean;
    separator: boolean;
  }

  let { items }: { items: MenuItem[] } = $props();

  let list: HTMLDivElement | undefined = $state();

  // O menu recebe o foco ao abrir, para as setas funcionarem.
  $effect(() => {
    void items;
    list?.focus();
  });

  function onkeydown(event: KeyboardEvent) {
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const buttons = [...(list?.querySelectorAll<HTMLButtonElement>("button:enabled") ?? [])];
    if (buttons.length === 0) return;
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const last = buttons.length - 1;
    const next = {
      ArrowDown: current < last ? current + 1 : 0,
      ArrowUp: current > 0 ? current - 1 : last,
      Home: 0,
      End: last,
    }[event.key as "ArrowDown"];
    buttons[next].focus();
  }
</script>

<!-- Alturas (item 30px, separador 9px, margem 6px) espelham `popover/menu.rs`. -->
<div
  bind:this={list}
  role="menu"
  tabindex="-1"
  {onkeydown}
  class="box-border h-screen w-screen overflow-y-auto bg-window-solid p-[6px] shadow-[inset_0_0_0_1px_var(--separator)] outline-none"
>
  <div class="popover-in">
    {#each items as item, index (index)}
      {#if item.separator}
        <div role="separator" class="mx-2 my-[4px] h-px bg-separator"></div>
      {:else}
        <button
          type="button"
          role={item.checked ? "menuitemcheckbox" : "menuitem"}
          aria-checked={item.checked ? true : undefined}
          disabled={!item.enabled}
          onclick={() => void invoke("menu_pick", { id: item.id })}
          onpointerenter={(e) => e.currentTarget.focus()}
          class={cn(
            "flex h-[30px] w-full items-center gap-2 rounded-md px-2 text-left text-body text-fg outline-none",
            "focus:bg-accent focus:text-on-accent disabled:text-fg-3",
          )}
        >
          <span class="flex size-3.5 shrink-0 items-center justify-center">
            {#if item.checked}<Check class="size-3.5" strokeWidth={2} />{/if}
          </span>
          <span class="min-w-0 flex-1 truncate">{item.label}</span>
          {#if item.shortcut}
            <span class="shrink-0 text-caption opacity-60">{item.shortcut}</span>
          {/if}
        </button>
      {/if}
    {/each}
  </div>
</div>
