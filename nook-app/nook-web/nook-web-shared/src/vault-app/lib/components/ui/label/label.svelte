<script lang="ts" module>
  const labelVariants = {
    default: 'nk-field-label',
    caption: 'text-xs font-medium text-foreground',
    block: 'block text-sm font-medium',
    'sr-only': 'sr-only',
    plain: '',
  }
</script>

<script lang="ts">
  import type { HTMLLabelAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'

  type LabelProps = HTMLLabelAttributes & {
    ref?: ReturnType<typeof $state<HTMLLabelElement>>
    variant?: keyof typeof labelVariants
  }

  let {
    ref = $bindable(),
    variant = 'default',
    class: className,
    children,
    ...restProps
  }: LabelProps = $props()
</script>

<label bind:this={ref} class={cn(labelVariants[variant], className)} {...restProps}>
  {@render children?.()}
</label>
