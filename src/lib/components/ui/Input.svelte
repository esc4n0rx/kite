<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";
  import { cn } from "$lib/utils";

  interface Props extends HTMLInputAttributes {
    value?: string;
  }

  let { value = $bindable(""), class: className, type = "text", ...rest }: Props = $props();
</script>

<input
  {type}
  bind:value
  class={cn(
    "h-8 w-full rounded-md bg-control px-3 text-body text-fg focus-ring transition-colors outline-none select-text placeholder:text-fg-3 hover:bg-control-hover disabled:opacity-40 aria-[invalid=true]:ring-1 aria-[invalid=true]:ring-danger",
    className,
  )}
  {...rest}
/>
