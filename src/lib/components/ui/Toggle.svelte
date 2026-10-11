<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { cn } from "$lib/utils";

  interface Props extends Omit<HTMLButtonAttributes, "children"> {
    checked?: boolean;
    /** Nome acessível (ex.: "Modo escuro"). */
    label: string;
  }

  let { checked = $bindable(false), label, class: className, ...rest }: Props = $props();
</script>

<!-- Interruptor estilo macOS (`role="switch"`). -->
<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  data-state={checked ? "checked" : "unchecked"}
  onclick={() => (checked = !checked)}
  class={cn(
    "inline-flex h-5.5 w-9.5 shrink-0 items-center rounded-full bg-control p-0.5 focus-ring transition-colors disabled:opacity-40 data-[state=checked]:bg-success",
    className,
  )}
  {...rest}
>
  <span
    class="block size-4.5 rounded-full bg-knob shadow-sm transition-transform data-[state=checked]:translate-x-4"
    data-state={checked ? "checked" : "unchecked"}
  ></span>
</button>
