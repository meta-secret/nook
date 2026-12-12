<script lang="ts">
  import type { HTMLTextareaAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'
  import { FieldVariants } from '../input/field-variants'

  type TextareaProps = Omit<HTMLTextareaAttributes, 'value'> & {
    ref?: ReturnType<typeof $state<HTMLTextAreaElement>>
    value?: string
    variant?: keyof typeof FieldVariants.textarea
  }

  // Preserve Svelte’s unmounted ref and native form defaults until the caller binds a value.
  let {
    ref = $bindable(),
    value = $bindable(),
    variant = 'default',
    class: className,
    ...restProps
  }: TextareaProps = $props()
</script>

<textarea bind:this={ref} class={cn(FieldVariants.textarea[variant], className)} {...restProps} bind:value></textarea>
