<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { cn } from "$lib/utils";

  type Variant = "primary" | "secondary" | "ghost" | "destructive";
  type Size = "sm" | "md" | "lg";

  interface Props extends HTMLButtonAttributes {
    variant?: Variant;
    size?: Size;
    children: Snippet;
  }

  let { variant = "secondary", size = "md", class: className, children, ...rest }: Props = $props();

  const variants: Record<Variant, string> = {
    primary: "bg-accent text-on-accent hover:bg-accent-hover",
    secondary: "bg-control text-fg hover:bg-control-hover",
    ghost: "text-fg-2 hover:bg-control hover:text-fg",
    destructive: "bg-danger/15 text-danger hover:bg-danger/25",
  };
  const sizes: Record<Size, string> = {
    sm: "h-7 px-2.5 text-caption",
    md: "h-8 px-3.5 text-body",
    lg: "h-10 px-5 text-subtitle",
  };
</script>

<button
  type="button"
  class={cn(
    "inline-flex shrink-0 items-center justify-center gap-1.5 rounded-md font-medium whitespace-nowrap focus-ring transition-colors select-none disabled:pointer-events-none disabled:opacity-40 [&_svg]:size-4 [&_svg]:shrink-0",
    variants[variant],
    sizes[size],
    className,
  )}
  {...rest}
>
  {@render children()}
</button>
