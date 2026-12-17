<!-- The editor owns both the draft value and its visibility across renders. -->
<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements'
  import { Eye, EyeOff } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import type { VaultState } from '$lib/vault.svelte'

  type FieldAttributes = Pick<
    HTMLInputAttributes,
    'autocomplete' | 'inputmode' | 'placeholder' | 'required' | 'spellcheck'
  >

  let {
    vault,
    id,
    toggleTestId,
    value = $bindable(''),
    shown = $bindable(false),
    class: className,
    ...attributes
  }: FieldAttributes & {
    vault: VaultState
    id: string
    toggleTestId: string
    value: string
    /** Binds the editor's existing visibility flags directly to aria-pressed. */
    shown: boolean
    class: string
  } = $props()
</script>

<div class="relative">
  <Input
    {id}
    data-testid={id}
    type={shown ? 'text' : 'password'}
    bind:value
    class="min-h-11 pr-12 {className}"
    {...attributes}
  />
  <Button
    variant="icon-action"
    type="button"
    class="absolute right-0 top-1/2 size-11 -translate-y-1/2"
    aria-label={shown
      ? vault.t(I18N_KEYS.VaultHideValue)
      : vault.t(I18N_KEYS.VaultShowValue)}
    aria-pressed={shown}
    data-testid={toggleTestId}
    onclick={() => (shown = !shown)}
  >
    {#if shown}
      <EyeOff class="size-4" />
    {:else}
      <Eye class="size-4" />
    {/if}
  </Button>
</div>
