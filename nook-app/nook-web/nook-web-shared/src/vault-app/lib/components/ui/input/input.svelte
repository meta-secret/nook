<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'
  import { FieldVariants } from './field-variants'
  import { InputOwnership, NativeInputType } from './input-ownership'

  type InputProps = Omit<HTMLInputAttributes, 'value' | 'defaultValue'> & {
    defaultValue?: string | number
    value?: string | number
    variant?: keyof typeof FieldVariants.input
    ownership?: InputOwnership
  }

  let {
    defaultValue = '',
    value = $bindable(defaultValue),
    variant = 'default',
    class: className,
    type = NativeInputType.Text,
    ownership = InputOwnership.Bound,
    ...restProps
  }: InputProps = $props()

  const classes = $derived(cn(FieldVariants.input[variant], className))
</script>

{#if type === NativeInputType.File || ownership === InputOwnership.DOM}
  <!-- Only the browser owns file selections and import passwords. -->
  <input {type} class={classes} {...restProps} />
{:else if ownership === InputOwnership.Controlled}
  <!-- defaultValue would mirror a value attribute onto the live field. -->
  <input {type} class={classes} {...restProps} {value} />
{:else}
  <input {type} class={classes} {...restProps} {defaultValue} bind:value />
{/if}
