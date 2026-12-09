<script lang="ts">
  import {
    ChevronDown,
    KeyRound,
    LoaderCircle,
    LogIn,
    RefreshCw,
    Send,
    Vault,
  } from '@lucide/svelte'
  import GuidedInventoryVaults from './GuidedInventoryVaults.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    IdentityDecisionText,
    type PlannedDecision,
  } from './identity-plan.svelte'
  import {
    recoverableWithPassphrase,
    SetupIdentityOffer,
    setupIdentityOffer,
  } from './setup-identity-offer'

  let {
    vault,
    choice,
    repeatedName,
    discovering,
    usable,
    justRequested,
    disabled,
    onDecide,
    onUse,
    onCheck,
  }: {
    vault: VaultState
    repeatedName: boolean
    discovering: boolean
    usable: boolean
    justRequested: boolean
    choice: PlannedDecision['choice']
    disabled: boolean
    onDecide: (pick: PlannedDecision) => Promise<void>
    onUse: (choice: PlannedDecision['choice']) => Promise<void>
    onCheck: (choice: PlannedDecision['choice']) => Promise<void>
  } = $props()
  const text = $derived(new IdentityDecisionText(vault))
  const publicId = $derived(
    choice.identity.words.join('-') || choice.identity.shortId,
  )
  const name = $derived(
    choice.identity.name.state === 'named' ? choice.identity.name.name : '',
  )
  const showName = $derived(Boolean(name.trim() && name !== publicId))
  const idFirst = $derived(repeatedName || !showName)
  const countId = $props.id()
  const stores = $derived.by(() => {
    const listed = new Map(choice.vaults.map((row) => [row.storeId, row]))
    const links = new Map(
      choice.details.vaults.map((link) => [link.store_id, link]),
    )
    const linkedOnly = [...links.values()].filter(
      (link) => !listed.has(link.store_id),
    )
    return { listed: [...listed.values()], linkedOnly }
  })
  const count = $derived(stores.listed.length + stores.linkedOnly.length)
  const headingId = `${countId}-standing`
  const continuation = $derived.by((): PlannedDecision | false =>
    choice.setup.kind === 'continue'
      ? { choice, decision: choice.setup.decision }
      : false,
  )
  const waiting = $derived(
    justRequested || setupIdentityOffer(choice) === SetupIdentityOffer.Check,
  )
  const standing = $derived(
    justRequested
      ? vault.t(I18N_KEYS.AccessCheckIdentityRequested)
      : choice.setup.kind === 'inUse'
        ? vault.t(I18N_KEYS.FirstRunIdentityInUse)
        : text.standing(choice),
  )

  const recovery = $derived(recoverableWithPassphrase(choice))
  const checkPasskey = $derived(
    !discovering && choice.passkey_check === 'Available',
  )
  const options = $derived(recovery || checkPasskey)
  const canRequest = $derived(
    !waiting && choice.decisions.includes('askToJoin'),
  )
  const explainStanding = $derived(
    !(
      canRequest &&
      (choice.standing.kind === 'unchecked' ||
        choice.standing.kind === 'deviceKeyNotMember')
    ) && !usable,
  )

  let opening = $state(false)
  async function openKeyring(): Promise<void> {
    if (opening || disabled) return
    opening = true
    try {
      await onUse(choice)
    } finally {
      opening = false
    }
  }

  function decide(decision: PlannedDecision['decision']): void {
    const pick: PlannedDecision = { choice, decision }
    void onDecide(pick)
  }
</script>

{#snippet identifier()}
  <span
    class="identity-id"
    class:primary={idFirst}
    data-testid="inventory-keyring-id"
    title={choice.identity.identityId}
  >
    <span class="sr-only"
      >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}
    </span>{publicId}
  </span>
{/snippet}

{#snippet useKeyring()}
  <button
    type="button"
    class="device-setup-primary membership"
    disabled={disabled || opening}
    aria-busy={opening}
    data-testid="setup-identity-continue"
    onclick={openKeyring}
  >
    {#if opening}
      <LoaderCircle
        size={15}
        class="motion-safe:animate-spin"
        aria-hidden="true"
      />
      {vault.t(I18N_KEYS.CloudInventoryOpeningKeyring)}
    {:else}
      <LogIn size={15} aria-hidden="true" />
      {vault.t(I18N_KEYS.CloudInventoryAddKeyring)}
    {/if}
  </button>
  <span class="sr-only" role="status"
    >{opening ? vault.t(I18N_KEYS.CloudInventoryOpeningKeyring) : ''}</span
  >
{/snippet}

{#snippet otherActions()}
  <div class="keyring-actions">
    {#if recovery}
      <button
        type="button"
        class="device-setup-secondary"
        {disabled}
        data-testid="setup-identity-recover"
        onclick={() => decide('recoverWithPassphrase')}
        >{vault.t(I18N_KEYS.RecoveryPassphraseRecoverAction)}</button
      >
    {/if}
    {#if checkPasskey}
      <button
        type="button"
        class="device-setup-secondary"
        {disabled}
        data-testid="inventory-check-access"
        onclick={() => void onCheck(choice)}
        >{vault.t(I18N_KEYS.AccessCheckEntryLink)}</button
      >
    {/if}
  </div>
{/snippet}

<details
  class="keyring"
  data-testid="setup-identity"
  data-identity-id={choice.identity.identityId}
  data-setup={choice.setup.kind}
>
  <summary data-testid="inventory-keyring-toggle">
    <span class="keyring-mark"
      ><KeyRound size={20} strokeWidth={1.75} aria-hidden="true" /></span
    >
    <span class="identity">
      {#if idFirst}{@render identifier()}{:else}
        <span class="primary" data-testid="provider-vault-identity"
          >{name}</span
        >
      {/if}
      <span class="meta">
        {#if idFirst && showName}
          <span data-testid="provider-vault-identity">{name}</span>
        {:else if !idFirst}{@render identifier()}{/if}
        <span
          id={countId}
          class="vault-count"
          class:sr-only={count === 1}
          data-testid="inventory-vault-count"
        >
          <Vault size={13} strokeWidth={1.75} aria-hidden="true" />
          <span class="sr-only">{vault.t(I18N_KEYS.WorkspaceStatsVaults)}</span>
          {count}
        </span>
      </span>
    </span>
    <span class="chevron-box"
      ><ChevronDown size={16} class="chevron" aria-hidden="true" /></span
    >
  </summary>
  <div class="keyring-details">
    {#if discovering && canRequest}
      <p class="standing" id={headingId}>
        {vault.t(I18N_KEYS.CloudInventoryRequestGuidance)}
      </p>
    {:else if explainStanding}
      <p
        class="standing"
        id={headingId}
        data-testid="provider-identity-standing"
      >
        {standing}
      </p>
    {/if}
    {#if count}
      <GuidedInventoryVaults
        {vault}
        {stores}
        {countId}
        standing={explainStanding ? standing : ''}
      />
    {/if}
    <div class="membership-actions">
      {#if usable}
        {@render useKeyring()}
      {:else if continuation && !discovering}
        {@const pick = continuation}
        <button
          type="button"
          class="device-setup-primary membership"
          {disabled}
          data-testid="setup-identity-continue"
          onclick={() => void onDecide(pick)}
        >
          <LogIn size={15} aria-hidden="true" />
          {text.decision(pick)}
        </button>
      {/if}
      {#if waiting}
        <button
          type="button"
          class="device-setup-primary membership"
          {disabled}
          aria-describedby={headingId}
          data-testid="setup-identity-check"
          onclick={() => decide('finishJoining')}
        >
          <RefreshCw size={15} aria-hidden="true" />
          {vault.t(I18N_KEYS.CloudInventoryCheckJoin)}
        </button>
      {:else if canRequest}
        <button
          type="button"
          class="device-setup-primary membership"
          {disabled}
          {...discovering ? { 'aria-describedby': headingId } : {}}
          data-testid="setup-identity-join"
          onclick={() => decide('askToJoin')}
        >
          <Send size={15} aria-hidden="true" />
          {vault.t(I18N_KEYS.CloudInventoryRequestJoin)}
        </button>
      {/if}
      {#if options}
        {#if continuation || canRequest || waiting}
          <details class="keyring-options">
            <summary data-testid="inventory-keyring-options"
              >{vault.t(I18N_KEYS.CloudInventoryKeyringOptions)}</summary
            >
            {@render otherActions()}
          </details>
        {:else}
          {@render otherActions()}
        {/if}
      {/if}
    </div>
  </div>
</details>

<style>
  .keyring {
    border-left: 2px solid var(--primary);
    border-radius: var(--radius);
    background: var(--card);
    transition: background-color 120ms;
  }
  .keyring > summary:hover {
    background: color-mix(in oklab, var(--card), var(--foreground) 5%);
  }
  .keyring > summary {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.875rem;
    padding: 0.875rem 1rem;
    min-height: 44px;
    cursor: pointer;
    list-style: none;
  }
  .keyring > summary::-webkit-details-marker {
    display: none;
  }
  summary:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -2px;
  }
  .keyring-mark {
    display: grid;
    place-items: center;
    width: 2.5rem;
    height: 2.5rem;
    border-radius: var(--radius);
    background: var(--background);
    color: var(--foreground);
  }
  .identity {
    display: grid;
    gap: 0.2rem;
    min-width: 0;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .identity-id {
    font-family: var(--font-mono);
  }
  .identity .primary {
    color: var(--foreground);
    font-weight: 600;
    font-size: 1rem;
  }
  .identity .identity-id.primary {
    font-size: 0.9375rem;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
  }
  .meta:not(:has(> :not(.sr-only))) {
    display: none;
  }
  .vault-count:not(.sr-only) {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    font: 0.75rem var(--font-mono);
  }
  .chevron-box {
    display: grid;
    place-items: center;
    width: 1.5rem;
    color: var(--muted-foreground);
    transition: color 120ms;
  }
  summary:hover .chevron-box {
    color: var(--foreground);
  }
  .chevron-box :global(.chevron) {
    transition: transform 150ms;
  }
  .keyring[open] .chevron-box :global(.chevron) {
    transform: rotate(180deg);
  }
  /* Details nest under the keyring name, aligned with its text column. */
  .keyring-details {
    display: grid;
    gap: 0.75rem;
    padding: 0 1rem 1rem 4.375rem;
    container-type: inline-size;
  }
  @media (max-width: 30rem) {
    .keyring-details {
      padding-inline-start: 1rem;
    }
  }
  .membership-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    justify-content: flex-start;
    align-items: center;
  }
  .membership-actions:empty {
    display: none;
  }
  .standing {
    color: var(--setup-quiet);
    overflow-wrap: anywhere;
    font-size: 0.8125rem;
    line-height: 1.45;
  }
  .keyring-details button.membership {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    width: auto;
    min-height: 2.5rem;
    padding-inline: 1rem;
    font-size: 0.875rem;
  }
  @container (max-width: 24rem) {
    .keyring-details button.membership {
      width: 100%;
      padding-inline: 0.375rem;
      gap: 0.375rem;
    }
  }
  .membership :global(svg) {
    flex: none;
  }
  .keyring-options {
    max-width: 100%;
  }
  .keyring-options[open] {
    flex-basis: 100%;
  }
  .keyring-options summary {
    width: fit-content;
    max-width: 100%;
    min-height: 44px;
    padding-block: 0.7rem;
    cursor: pointer;
    color: var(--setup-quiet);
    font-size: 0.875rem;
  }
  .keyring-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    column-gap: 1rem;
  }
</style>
