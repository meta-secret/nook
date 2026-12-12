<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'
  import { FieldVariants } from './field-variants'
  import { InputOwnership } from './input-ownership'

  type InputProps = Omit<HTMLInputAttributes, 'value'> & {
    ref?: ReturnType<typeof $state<HTMLInputElement>>
    value?: string | number
    variant?: keyof typeof FieldVariants.input
    ownership?: InputOwnership
  }

  // Preserve Svelte’s unmounted ref and native form defaults until the caller binds a value.
  let {
    ref = $bindable(),
    value = $bindable(),
    variant = 'default',
    class: className,
    type = 'text',
    ownership = InputOwnership.Bound,
    ...restProps
  }: InputProps = $props()

  const classes = $derived(cn(FieldVariants.input[variant], className))
</script>

{#if type === 'file'}
  <!-- File selections must stay outside reactive state. -->
  <input bind:this={ref} {type} class={classes} {...restProps} />
{:else if ownership === InputOwnership.DOM}
  <input bind:this={ref} {type} class={classes} {...restProps} {value} />
{:else}
  <input bind:this={ref} {type} class={classes} {...restProps} bind:value />
{/if}
