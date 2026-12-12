<script lang="ts">
  import type { HTMLTextareaAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'
  import { FieldVariants } from '../input/field-variants'

  type TextareaProps = Omit<HTMLTextareaAttributes, 'value' | 'defaultValue'> & {
    defaultValue?: string
    value?: string
    variant?: keyof typeof FieldVariants.textarea
  }

  let {
    defaultValue = '',
    value = $bindable(defaultValue),
    variant = 'default',
    class: className,
    ...restProps
  }: TextareaProps = $props()
</script>

<textarea class={cn(FieldVariants.textarea[variant], className)} {...restProps} {defaultValue} bind:value></textarea>
