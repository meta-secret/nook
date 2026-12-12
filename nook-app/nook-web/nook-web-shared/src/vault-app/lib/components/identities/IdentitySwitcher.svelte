<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { Snippet } from 'svelte'
  import { Check, ChevronDown } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    IdentityCardStatus,
    type IdentityCardView,
  } from './identity-card-model'

  let {
    vault,
    cards,
    selected,
    busy,
    onChoose,
    actions,
    switcherId,
  }: {
    switcherId: string
    actions: Snippet<[() => void]>
    vault: VaultState
    cards: readonly IdentityCardView[]
    selected: IdentityCardView
    busy: boolean
    onChoose: (card: IdentityCardView) => void
  } = $props()

  const listId = $props.id()
  let trigger: HTMLButtonElement
  let expanded = $state(false)
  const statuses = {
    [IdentityCardStatus.Locked]: I18N_KEYS.WorkspaceStatusLocked,
    [IdentityCardStatus.Unlocked]: I18N_KEYS.WorkspaceStatusUnlocked,
    [IdentityCardStatus.Inactive]: I18N_KEYS.WorkspaceStatusInactive,
    [IdentityCardStatus.Elsewhere]: I18N_KEYS.WorkspaceStatusElsewhere,
  } satisfies Record<IdentityCardStatus, string>

  function dismiss(): void {
    expanded = false
    trigger.focus()
  }

  function escape(event: KeyboardEvent): void {
    if (
      expanded &&
      event.key === 'Escape' &&
      trigger.parentElement?.contains(document.activeElement)
    ) {
      event.stopPropagation()
      dismiss()
    }
  }

  function label(card: IdentityCardView): string {
    return card.label || vault.t(I18N_KEYS.WorkspaceIdentityFallback)
  }

  function identifier(card: IdentityCardView): string {
    const sameName = cards.filter((other) => label(other) === label(card))
    const fingerprint = card.fingerprint.join('-')
    if (
      fingerprint &&
      !sameName.some(
        (other) =>
          other.identityId !== card.identityId &&
          other.fingerprint.join('-') === fingerprint,
      )
    )
      return ''
    const suffix = card.identityId.slice(-8)
    if (
      sameName.some(
        (other) =>
          other.identityId !== card.identityId &&
          other.identityId.endsWith(suffix),
      )
    )
      return card.identityId
    return suffix
  }
</script>

<svelte:window onkeydown={escape} />

<Button
  variant="plain"
  class="inline-flex min-h-10 shrink-0 items-center gap-2 border border-input bg-background px-2 text-sm font-medium hover:bg-accent disabled:opacity-50"
  aria-label={vault.t(I18N_KEYS.WorkspaceSwitchIdentity)}
  title={vault.t(I18N_KEYS.WorkspaceSwitchIdentity)}
  id={switcherId}
  data-testid="identity-switcher"
  bind:ref={trigger}
  disabled={busy}
  aria-expanded={expanded}
  aria-controls={listId}
  onclick={() => (expanded = !expanded)}
>
  <span class="hidden @md:inline"
    >{vault.t(I18N_KEYS.WorkspaceSwitchIdentity)}</span
  >
  <span class:rotate-180={expanded} aria-hidden="true"
    ><ChevronDown class="size-4" /></span
  >
</Button>
<div class="min-w-0 basis-full" id={listId} hidden={!expanded}>
  {#if expanded}
    {#if cards.length > 1}
      <ul
        class="mb-2 max-h-72 overflow-y-auto overscroll-contain divide-y divide-border border border-border bg-background"
      >
        {#each cards as card (card.identityId)}
          {@const chosen = selected.identityId === card.identityId}
          {@const id = identifier(card)}
          <li>
            <Button
              variant="plain"
              class="grid w-full grid-cols-[1rem_minmax(0,1fr)] items-center gap-x-3 px-3 py-2.5 text-left hover:bg-accent focus-visible:outline-offset-[-2px] aria-pressed:bg-muted"
              data-testid="identity-switch-option"
              data-identity-id={card.identityId}
              data-status={card.status}
              aria-pressed={chosen}
              disabled={busy}
              onclick={() => {
                dismiss()
                onChoose(card)
              }}
            >
              <span aria-hidden="true"
                >{#if chosen}<Check class="size-4" />{/if}</span
              >
              <span
                class="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 text-sm"
              >
                <span class="min-w-0 [overflow-wrap:anywhere]">
                  <span class="font-medium">{label(card)}</span>
                  {#if id}<span
                      class="ml-1 font-mono text-xs text-muted-foreground"
                      >#{id}</span
                    >{/if}
                  {#if card.fingerprint.length}
                    <span class="block font-mono text-xs text-muted-foreground"
                      >{card.fingerprint.join('-')}</span
                    >
                  {/if}
                </span>
                <span class="text-xs text-muted-foreground"
                  >{vault.t(statuses[card.status])}</span
                >
              </span>
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
    {@render actions(dismiss)}
  {/if}
</div>
