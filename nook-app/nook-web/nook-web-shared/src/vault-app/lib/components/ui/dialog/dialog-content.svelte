<script lang="ts">
  import { Dialog as DialogPrimitive } from "bits-ui";
  import { cn, type WithoutChild } from "$lib/utils.js";

  let {
    class: className,
    children,
    ...restProps
  }: Omit<WithoutChild<DialogPrimitive.ContentProps>, "ref"> = $props();
</script>

<DialogPrimitive.Portal>
  <!-- Keep fixed descendants anchored to the viewport in full-screen dialogs. -->
  <DialogPrimitive.Content
    data-slot="dialog-content"
    class={cn(
      "fixed inset-0 z-40 w-full overflow-y-auto bg-background text-foreground contain-none! animate-in fade-in duration-300",
      className,
    )}
    {...restProps}
  >
    {@render children?.()}
  </DialogPrimitive.Content>
</DialogPrimitive.Portal>
