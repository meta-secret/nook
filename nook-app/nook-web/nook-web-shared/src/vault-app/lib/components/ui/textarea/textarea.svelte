<script lang="ts">
  import type { HTMLTextareaAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'
  import { textareaVariants } from '../input/field-variants'

  type TextareaProps = Omit<HTMLTextareaAttributes, 'value'> & {
    ref?: ReturnType<typeof $state<HTMLTextAreaElement>>
    value?: string
    variant?: keyof typeof textareaVariants
  }

  let {
    ref = $bindable(),
    value = $bindable(),
    variant = 'default',
    class: className,
    ...restProps
  }: TextareaProps = $props()
</script>

<textarea bind:this={ref} class={cn(textareaVariants[variant], className)} {...restProps} bind:value></textarea>
