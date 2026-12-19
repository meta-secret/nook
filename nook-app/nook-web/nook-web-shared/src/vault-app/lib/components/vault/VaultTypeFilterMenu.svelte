<!--
The open section's type filter as one compact menu: a framed button naming the
chosen type, opening the section's types as a list beneath it. An in-app list,
never an OS dropdown; arrows move through it and Escape closes it.
-->
<script lang="ts">
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Button } from '$lib/components/ui/button'
  import { tick } from 'svelte'
  import { Check, ChevronDown, ListFilter } from '@lucide/svelte'
  import type { NookSecretTypeFilter } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { VaultSectionDefinition } from '$lib/vault/secret-sections'

  let {
    vault,
    definition,
    onSelect,
  }: {
    vault: VaultState
    definition: VaultSectionDefinition
    onSelect: (filter: NookSecretTypeFilter) => void
  } = $props()

  type TypeOption = {
    readonly filter: NookSecretTypeFilter
    readonly testId: string
    readonly label: string
  }

  const options = $derived<readonly TypeOption[]>([
    {
      filter: definition.allFilter,
      testId: 'secret-type-filter-all',
      label: vault.t(I18N_KEYS.VaultFilterAllTypes),
    },
    ...definition.types.map((entry) => {
      const option: TypeOption = {
        filter: entry.filter,
        testId: `secret-type-filter-${entry.testId}`,
        label: vault.t(entry.labelKey),
      }
      return option
    }),
  ])
  const chosen = $derived(
    options.find((option) => option.filter === vault.secretTypeFilter) ||
      options[0],
  )

  let open = $state(false)
  let root: HTMLDivElement
  const trigger = new FormControlFocus<HTMLButtonElement>()

  async function showOptions(): Promise<void> {
    open = true
    await tick()
    root.querySelector<HTMLButtonElement>('[aria-selected="true"]')?.focus()
  }

  function dismiss(): void {
    open = false
    trigger.focus()
  }

  function choose(filter: NookSecretTypeFilter): void {
    onSelect(filter)
    dismiss()
  }

  function navigateOptions(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      dismiss()
      return
    }
    const buttons = Array.from(
      root.querySelectorAll<HTMLButtonElement>('[role="option"]'),
    )
    const index = buttons.findIndex((button) => button === event.currentTarget)
    let next: number
    switch (event.key) {
      case 'ArrowDown':
        next = (index + 1) % buttons.length
        break
      case 'ArrowUp':
        next = (index + buttons.length - 1) % buttons.length
        break
      case 'Home':
        next = 0
        break
      case 'End':
        next = buttons.length - 1
        break
      default:
        return
    }
    event.preventDefault()
    buttons[next]?.focus()
  }

  function closeOutside(event: MouseEvent): void {
    const target = event.target
    if (target instanceof Node && !root.contains(target)) open = false
  }

  $effect(() => {
    if (!open) return
    document.addEventListener('click', closeOutside)
    return () => document.removeEventListener('click', closeOutside)
  })
</script>

<div
  bind:this={root}
  class="nk-type-menu"
  onfocusout={(event) => {
    if (
      event.relatedTarget instanceof Node &&
      !root.contains(event.relatedTarget)
    )
      open = false
  }}
>
  <Button
    variant="plain"
    {@attach trigger.attach}
    type="button"
    class="nk-type-menu-trigger"
    aria-haspopup="listbox"
    title={chosen ? chosen.label : ''}
    data-filtered={vault.secretTypeFilter !== definition.allFilter}
    aria-expanded={open}
    aria-label={vault.t(definition.copy.filterGroupKey)}
    data-testid="secret-type-filter"
    onclick={() => {
      if (open) dismiss()
      else void showOptions()
    }}
    onkeydown={(event: KeyboardEvent) => {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault()
        void showOptions()
      }
    }}
  >
    <ListFilter class="nk-filter-icon size-5" aria-hidden="true" />
    <span class="min-w-0 truncate">{chosen ? chosen.label : ''}</span>
    <ChevronDown class="size-4 flex-none" aria-hidden="true" />
  </Button>
  {#if open}
    <ul
      role="listbox"
      aria-label={vault.t(definition.copy.filterGroupKey)}
      class="nk-type-menu-list"
      data-testid="secret-type-filter-options"
    >
      {#each options as option (option.filter)}
        <li role="presentation">
          <Button
            variant="plain"
            type="button"
            role="option"
            tabindex={-1}
            class="nk-type-menu-option"
            aria-selected={option.filter === vault.secretTypeFilter}
            data-testid={option.testId}
            onkeydown={navigateOptions}
            onclick={() => choose(option.filter)}
          >
            <span class="min-w-0 flex-1 truncate">{option.label}</span>
            {#if option.filter === vault.secretTypeFilter}
              <Check class="size-3.5 flex-none" aria-hidden="true" />
            {/if}
          </Button>
        </li>
      {/each}
    </ul>
  {/if}
</div>
