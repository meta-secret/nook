<script lang="ts">
  import { Select as SelectPrimitive } from "bits-ui";
  import { cn, type WithoutChild } from "$lib/utils.js";
  import ChevronDownIcon from "@lucide/svelte/icons/chevron-down";
  import { SelectTriggerSize } from "./select-trigger-state";

  let {
    class: className,
    children,
    size = SelectTriggerSize.Default,
    ...restProps
  }: Omit<WithoutChild<SelectPrimitive.TriggerProps>, "ref"> & {
    size?: SelectTriggerSize;
  } = $props();
</script>

<SelectPrimitive.Trigger
  data-slot="select-trigger"
  data-size={size}
  class={cn(
    "data-placeholder:text-muted-foreground hover:bg-accent gap-1.5 rounded-lg bg-secondary py-2 pr-2 pl-2.5 text-sm transition-colors select-none data-[size=default]:h-8 data-[size=sm]:h-7 data-[size=sm]:rounded-[min(var(--radius-md),10px)] *:data-[slot=select-value]:flex *:data-[slot=select-value]:gap-1.5 [&_svg:not([class*='size-'])]:size-4 flex w-fit items-center justify-between whitespace-nowrap disabled:cursor-not-allowed disabled:opacity-50 *:data-[slot=select-value]:line-clamp-1 *:data-[slot=select-value]:flex *:data-[slot=select-value]:items-center [&_svg]:pointer-events-none [&_svg]:shrink-0",
    className,
  )}
  {...restProps}
>
  {@render children?.()}
  <ChevronDownIcon class="text-muted-foreground size-4 pointer-events-none" />
</SelectPrimitive.Trigger>
