<script lang="ts">
  import buttonVariants, { type ButtonSize, type ButtonVariant } from './button-variants'
  import type { HTMLButtonAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'

  type ButtonProps = HTMLButtonAttributes & {
    ref?: ReturnType<typeof $state<HTMLButtonElement>>
    variant?: ButtonVariant
    size?: ButtonSize
  }

  // Svelte owns the native ref during mount and clears it on teardown.
  let {
    ref = $bindable(),
    class: className,
    variant = 'default',
    size = 'default',
    type = 'button',
    children,
    ...restProps
  }: ButtonProps = $props()

  const options: Parameters<typeof buttonVariants>[0] = $derived({ variant, size })
</script>

<button bind:this={ref} class={cn(buttonVariants(options), className)} {type} {...restProps}>
  {@render children?.()}
</button>
