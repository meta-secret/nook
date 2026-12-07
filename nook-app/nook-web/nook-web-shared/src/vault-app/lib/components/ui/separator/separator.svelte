<script lang="ts">
  import { Separator as SeparatorPrimitive } from "bits-ui";
  import { cn } from "$lib/utils.js";

  let {
    class: className,
    "data-slot": dataSlot = "separator",
    ...restProps
  }: Omit<SeparatorPrimitive.RootProps, "ref"> = $props();
</script>

<SeparatorPrimitive.Root
  data-slot={dataSlot}
  class={cn(
    "shrink-0 data-[orientation=horizontal]:h-3 data-[orientation=vertical]:w-3",
    className,
  )}
  {...restProps}
/>
