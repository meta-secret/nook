<!-- One labelled personal-data input; concealable ones get a show/hide toggle. -->
<script lang="ts">
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { cn } from '$lib/utils'
  import type { VaultState } from '$lib/vault.svelte'
  import { SlotWidth } from '../vault/secret-slot'
  import ConcealedInput from './ConcealedInput.svelte'
  import { FieldConcealment, type PersonalFieldSpec } from './personal-data-fields'

  let {
    vault,
    field,
    value = $bindable(''),
    shown = $bindable(false),
  }: {
    vault: VaultState
    field: PersonalFieldSpec<string>
    value?: string
    /** For concealable inputs: whether the value is currently shown. */
    shown?: boolean
  } = $props()

  const hintId = $derived(`${field.testId}-hint`)

  /** Format guidance under the input, linked to it for assistive technology. */
  const hint = $derived.by(() => {
    switch (field.hintKey) {
      case '':
        return { describedBy: {}, text: '' }
      default:
        return {
          describedBy: { 'aria-describedby': hintId },
          text: vault.t(field.hintKey),
        }
    }
  })

  const placeholder = $derived.by(() => {
    switch (field.placeholderKey) {
      case '':
        return ''
      default:
        return vault.t(field.placeholderKey)
    }
  })
</script>

<div
  class={cn('space-y-1.5', field.width === SlotWidth.Full && 'sm:col-span-2')}
>
  <Label for={field.testId}>{vault.t(field.labelKey)}</Label>
  {#if field.concealment === FieldConcealment.Concealable}
    <ConcealedInput
      {vault}
      id={field.testId}
      toggleTestId={`toggle-${field.testId}-visibility`}
      bind:value
      bind:shown
      {placeholder}
      autocomplete="off"
      spellcheck="false"
      class="font-mono"
    />
  {:else}
    <Input
      id={field.testId}
      type={field.inputType}
      data-testid={field.testId}
      bind:value
      {placeholder}
      autocomplete={field.autocomplete}
      {...hint.describedBy}
    />
  {/if}
  {#if hint.text}
    <p id={hintId} class="text-xs text-muted-foreground">{hint.text}</p>
  {/if}
</div>
