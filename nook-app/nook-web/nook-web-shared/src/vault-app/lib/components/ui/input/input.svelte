<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { cn } from '../../../utils'
  import { inputVariants } from './field-variants'
  import { InputOwnership } from './input-ownership'

  type InputProps = Omit<HTMLInputAttributes, 'value'> & {
    ref?: ReturnType<typeof $state<HTMLInputElement>>
    value?: string | number
    variant?: keyof typeof inputVariants
    ownership?: InputOwnership
  }

  let {
    ref = $bindable(),
    value = $bindable(),
    variant = 'default',
    class: className,
    type = 'text',
    ownership = InputOwnership.Bound,
    ...restProps
  }: InputProps = $props()

  const classes = $derived(cn(inputVariants[variant], className))
</script>

{#if type === 'file'}
  <!-- File selections must stay outside reactive state. -->
  <input bind:this={ref} {type} class={classes} {...restProps} />
{:else if ownership === InputOwnership.DOM}
  <input bind:this={ref} {type} class={classes} {...restProps} {value} />
{:else}
  <input bind:this={ref} {type} class={classes} {...restProps} bind:value />
{/if}
