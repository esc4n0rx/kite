<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Button from "./Button.svelte";
  import { cn } from "$lib/utils";

  type Size = "sm" | "md" | "lg";

  interface Props extends Omit<HTMLButtonAttributes, "children"> {
    /** Obrigatório: botão só de ícone não tem texto para o leitor de tela. */
    label: string;
    variant?: "primary" | "secondary" | "ghost" | "destructive";
    size?: Size;
    children: Snippet;
  }

  let {
    label,
    variant = "ghost",
    size = "md",
    class: className,
    children,
    ...rest
  }: Props = $props();

  const sizes: Record<Size, string> = { sm: "size-7", md: "size-8", lg: "size-10" };
</script>

<!-- Botão quadrado só com ícone; o `label` vira `aria-label` e tooltip nativo. -->
<Button
  aria-label={label}
  title={label}
  {variant}
  {size}
  class={cn("px-0", sizes[size], className)}
  {...rest}
>
  {@render children()}
</Button>
