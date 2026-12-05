<script lang="ts">
  import "../app.css";
  import { onMount, type Snippet } from "svelte";
  import { appearance } from "$lib/appearance.svelte";

  let { children }: { children: Snippet } = $props();

  // Shell e overlay acompanham as mudanças de tema e cor de destaque.
  onMount(() => appearance.watch());
</script>

{@render children()}
