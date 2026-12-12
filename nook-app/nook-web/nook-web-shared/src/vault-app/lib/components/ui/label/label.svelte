<script lang="ts">
  import type { HTMLLabelAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'

  const labelVariants = {
    default: 'nk-field-label',
    caption: 'text-xs font-medium text-foreground',
    block: 'block text-sm font-medium',
    'sr-only': 'sr-only',
    plain: '',
  }

  type LabelProps = HTMLLabelAttributes & {
    variant?: keyof typeof labelVariants
  }

  let {
    variant = 'default',
    class: className,
    children,
    ...restProps
  }: LabelProps = $props()
</script>

<label class={cn(labelVariants[variant], className)} {...restProps}>
  {@render children?.()}
</label>
