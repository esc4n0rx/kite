<script lang="ts">
  import { Toaster } from "svelte-sonner";

  const classes = {
    toast:
      "glass flex w-105 items-start gap-3 rounded-lg px-5 py-4 text-subtitle text-fg shadow-popover",
    error: "text-danger",
    success: "text-success",
    info: "text-info",
    title: "text-fg",
  };
</script>

<!-- Região de avisos (svelte-sonner), com o visual de vidro do design system. -->
<Toaster position="bottom-right" visibleToasts={4} toastOptions={{ unstyled: true, classes }} />
