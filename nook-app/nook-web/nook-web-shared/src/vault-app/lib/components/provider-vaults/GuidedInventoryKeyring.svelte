<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import {
    InventoryStandingKind,
    InventoryTagStatus,
  } from './inventory-tag-status'
  import {
    ArrowRight,
    ChevronDown,
    Fingerprint,
    LoaderCircle,
    RefreshCw,
    Send,
    Vault,
  } from '@lucide/svelte'
  import KeyringOrigin from './KeyringOrigin.svelte'
  import KeyringDetails from './KeyringDetails.svelte'
  import GuidedInventoryVaults from './GuidedInventoryVaults.svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringDecisionText,
    type PlannedDecision,
  } from './keyring-plan.svelte'
  import {
    recoverableWithPassphrase,
    SetupKeyringOffer,
    setupKeyringOffer,
  } from './setup-keyring-offer'

  let {
    vault,
    choice,
    repeatedName,
    discovering,
    requestGuidanceId,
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
    requestGuidanceId: string
    usable: boolean
    justRequested: boolean
    choice: PlannedDecision['choice']
    disabled: boolean
    onDecide: (pick: PlannedDecision) => Promise<void>
    onUse: (choice: PlannedDecision['choice']) => Promise<void>
    onCheck: (choice: PlannedDecision['choice']) => Promise<void>
  } = $props()
  const text = $derived(new KeyringDecisionText(vault))
  const publicId = $derived(
    choice.keyring.words.join('-') || choice.keyring.shortId,
  )
  const name = $derived(
    choice.keyring.name.state === 'named' ? choice.keyring.name.name : '',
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
    const registrations =
      choice.details.devices.state === 'Listed' &&
      choice.details.devices.registrations
    return {
      listed: [...listed.values()],
      linkedOnly,
      links,
      registrations: registrations || [],
    }
  })
  const count = $derived(stores.listed.length + stores.linkedOnly.length)
  const headingId = `${countId}-standing`
  const continuation = $derived.by((): PlannedDecision | false =>
    choice.setup.kind === 'continue'
      ? { choice, decision: choice.setup.decision }
      : false,
  )
  const waiting = $derived(
    justRequested || setupKeyringOffer(choice) === SetupKeyringOffer.Check,
  )
  const standing = $derived(
    justRequested
      ? vault.t(I18N_KEYS.AccessCheckIdentityRequested)
      : choice.setup.kind === 'inUse'
        ? vault.t(I18N_KEYS.FirstRunIdentityInUse)
        : text.standing(choice),
  )

  const recovery = $derived(recoverableWithPassphrase(choice))
  const showRecovery = $derived(
    discovering && recovery && !justRequested &&
      choice.standing.kind === InventoryStandingKind.DeviceKeyNotMember,
  )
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
      (choice.standing.kind === InventoryStandingKind.Unchecked ||
        choice.standing.kind === InventoryStandingKind.DeviceKeyNotMember)
    ) && !usable,
  )

  const tagStatus = $derived.by((): InventoryTagStatus => {
    if (usable || (continuation && !discovering)) return InventoryTagStatus.Ready
    if (waiting) return InventoryTagStatus.Requested
    if (discovering && choice.standing.kind === InventoryStandingKind.Unchecked)
      return InventoryTagStatus.Unchecked
    if (canRequest) return InventoryTagStatus.NotJoined
    return InventoryTagStatus.None
  })
  const statusKey: Record<
    Exclude<InventoryTagStatus, InventoryTagStatus.None>,
    I18nKey
  > = {
    [InventoryTagStatus.Ready]: I18N_KEYS.CloudInventoryStatusReady,
    [InventoryTagStatus.Requested]: I18N_KEYS.CloudInventoryStatusRequested,
    [InventoryTagStatus.Unchecked]: I18N_KEYS.CloudInventoryUnchecked,
    [InventoryTagStatus.NotJoined]: I18N_KEYS.CloudInventoryStatusNotJoined,
  }
  const monogram = $derived(
    (showName ? name.trim() : publicId).charAt(0).toUpperCase(),
  )
  const vaultsId = `${countId}-vaults`
  let vaultsOpen = $state(false)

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
    class="keyring-id"
    class:primary={idFirst}
    data-testid="inventory-keyring-id"
    title={choice.keyring.keyringId}
  >
    {#if !idFirst}<span class="nk-fingerprint-label"
        >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}</span
      >{:else}<span class="sr-only"
        >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}
      </span>{/if}{publicId}
  </span>
{/snippet}

{#snippet useKeyring()}
  <Button
    variant="plain"
    class="tag-action lead"
    disabled={disabled || opening}
    aria-busy={opening}
    data-testid="setup-keyring-continue"
    onclick={openKeyring}
  >
    {#if opening}
      <span>{vault.t(I18N_KEYS.CloudInventoryOpeningKeyring)}</span>
      <LoaderCircle
        size={16}
        class="motion-safe:animate-spin"
        aria-hidden="true"
      />
    {:else}
      <span>{vault.t(discovering && continuation && continuation.decision === 'finishJoining'
        ? I18N_KEYS.CloudInventoryOpen
        : I18N_KEYS.CloudInventoryAddKeyring)}</span>
      <ArrowRight size={16} aria-hidden="true" />
    {/if}
  </Button>
  <span class="sr-only" role="status"
    >{opening ? vault.t(I18N_KEYS.CloudInventoryOpeningKeyring) : ''}</span
  >
{/snippet}

{#snippet otherActions()}
  <div class="keyring-actions">
    {#if recovery}
      <Button
        variant="plain"
        class="tag-link"
        {disabled}
        data-testid="setup-keyring-recover"
        onclick={() => decide('recoverWithPassphrase')}
        >{vault.t(I18N_KEYS.RecoveryPassphraseRecoverAction)}</Button
      >
    {/if}
    {#if checkPasskey}
      <Button
        variant="plain"
        class="tag-link"
        {disabled}
        title={vault.t(I18N_KEYS.ProviderVaultsDeviceHint)}
        data-testid="inventory-check-access"
        onclick={() => void onCheck(choice)}
        >{vault.t(I18N_KEYS.AccessCheckEntryLink)}</Button
      >
    {/if}
  </div>
{/snippet}

<article
  class="key-tag"
  data-testid="setup-keyring"
  data-keyring-id={choice.keyring.keyringId}
  data-setup={choice.setup.kind}
>
  <span class="tag-mark relative inline-flex flex-none" aria-hidden="true">
    <span class="nk-monogram">{monogram}</span>
    <span class="nk-key-badge"><Fingerprint class="size-3" /></span>
  </span>
  <div class="tag-main">
    <span class="keyring">
      {#if idFirst}{@render identifier()}{/if}
      {#if showName}
        <span class:primary={!idFirst} data-testid="provider-vault-keyring"
          >{name}</span
        >
      {/if}
      {#if !idFirst}{@render identifier()}{/if}
    </span>
    <Button
      variant="plain"
      class="vault-toggle"
      data-testid="inventory-keyring-toggle"
      aria-expanded={vaultsOpen}
      aria-controls={vaultsId}
      disabled={!count}
      onclick={() => (vaultsOpen = !vaultsOpen)}
    >
      <span id={countId} class="vault-count" data-testid="inventory-vault-count">
        <Vault size={13} strokeWidth={1.75} aria-hidden="true" />
        <span class="sr-only">{vault.t(I18N_KEYS.WorkspaceStatsVaults)}</span>
        {count}
      </span>
      {#if count}<ChevronDown size={14} class="chevron" aria-hidden="true" />{/if}
    </Button>
  </div>
  <!-- The vaults read before the shared action; the grid still places
       the action at the side. -->
  <div class="tag-extra">
    <KeyringOrigin
      {vault}
      site={choice.details.site}
      createdAt={choice.details.created_at}
    />
    {#if explainStanding || choice.standing.kind === InventoryStandingKind.OpenedByPasskey}
      <p
        class="standing"
        id={headingId}
        data-testid="provider-keyring-standing"
      >
        {standing}
      </p>
    {/if}
    {#if count}
      <div id={vaultsId} hidden={!vaultsOpen}>
        <GuidedInventoryVaults
          {vault}
          {stores}
          {countId}
          standing={explainStanding ? standing : ''}
        />
      </div>
    {/if}
    {#if choice.details.devices.state === 'Listed'}
      <KeyringDetails {vault} devices={choice.details.devices} />
    {/if}
    {#if options}
      {#if !showRecovery && (continuation || canRequest || waiting)}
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
  <div class="tag-side">
    {#if tagStatus !== InventoryTagStatus.None}
      <span class="tag-status" data-status={tagStatus}
        >{vault.t(statusKey[tagStatus])}</span
      >
    {/if}
    <div class="membership-actions">
      {#if usable}
        {@render useKeyring()}
      {:else if continuation && !discovering}
        {@const pick = continuation}
        <Button
          variant="plain"
          class="tag-action lead"
          {disabled}
          data-testid="setup-keyring-continue"
          onclick={() => void onDecide(pick)}
        >
          <span>{text.decision(pick)}</span>
          <ArrowRight size={16} aria-hidden="true" />
        </Button>
      {/if}
      {#if waiting}
        <Button
          variant="plain"
          class="tag-action"
          {disabled}
          aria-describedby={headingId}
          data-testid="setup-keyring-check"
          onclick={() => decide('finishJoining')}
        >
          <span>{vault.t(I18N_KEYS.CloudInventoryCheckJoin)}</span>
          <RefreshCw size={15} aria-hidden="true" />
        </Button>
      {:else if canRequest}
        <Button
          variant="plain"
          class="tag-action"
          {disabled}
          {...discovering ? { 'aria-describedby': requestGuidanceId } : {}}
          data-testid="setup-keyring-join"
          onclick={() => decide('askToJoin')}
        >
          <span>{vault.t(I18N_KEYS.CloudInventoryRequestJoin)}</span>
          <Send size={15} aria-hidden="true" />
        </Button>
      {/if}
    </div>
  </div>
</article>

<style>
  /* A key tag laid out as a list row: mark | keyring | status + action. */
  .key-tag {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    grid-template-areas:
      'mark main side'
      'extra extra extra';
    align-items: center;
    column-gap: 0.875rem;
    min-width: 0;
    padding: 0.75rem;
    background: var(--card);
    border-radius: var(--button-radius-compact);
  }
  .tag-mark {
    grid-area: mark;
  }
  .tag-main {
    grid-area: main;
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 0.25rem 1rem;
    min-width: 0;
  }
  .tag-side {
    grid-area: side;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 0.875rem;
    min-width: 0;
  }
  .tag-extra {
    grid-area: extra;
    display: grid;
    gap: 0.5rem;
    min-width: 0;
    padding: 0.625rem 0 0 calc(2.75rem + 0.875rem);
  }
  .tag-extra:not(:has(> :not([hidden]))) {
    display: none;
  }
  @container keyrings (max-width: 34rem) {
    .key-tag {
      grid-template-columns: auto minmax(0, 1fr);
      grid-template-areas:
        'mark main'
        'side side'
        'extra extra';
      row-gap: 0.625rem;
    }
    .tag-main {
      padding-right: 1rem;
    }
    .tag-side {
      justify-content: space-between;
    }
    .tag-side:not(:has(.membership-actions > *)) {
      justify-content: flex-start;
    }
    .tag-extra {
      padding: 0;
    }
  }
  .tag-status {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--muted-foreground);
    font: 500 0.625rem var(--font-mono);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .tag-status::before {
    content: '';
    flex: none;
    width: 6px;
    height: 6px;
    border: 1px solid currentColor;
  }
  .tag-status[data-status='ready'] {
    color: var(--foreground);
  }
  .tag-status[data-status='ready']::before {
    background: currentColor;
  }
  .tag-status[data-status='requested']::before {
    transform: rotate(45deg);
  }
  .keyring {
    display: grid;
    gap: 0.2rem;
    min-width: 0;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .keyring .primary {
    color: var(--foreground);
    font-size: 1rem;
    font-weight: 600;
  }
  .keyring-id {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font: 0.75rem var(--font-mono);
  }
  .keyring .keyring-id.primary {
    display: block;
    font: 600 0.9375rem var(--font-mono);
  }
  .standing {
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .key-tag :global(button.vault-toggle) {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    min-height: 2.75rem;
    color: var(--muted-foreground);
    font: 0.75rem var(--font-mono);
  }
  .key-tag :global(.vault-toggle:enabled:hover) {
    color: var(--foreground);
  }
  .key-tag :global(.vault-toggle:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .vault-count {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }
  .key-tag :global(.vault-toggle .chevron) {
    transition: transform 150ms;
  }
  .key-tag :global(.vault-toggle[aria-expanded='true'] .chevron) {
    transform: rotate(180deg);
  }
  .membership-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.5rem;
  }
  .membership-actions:empty {
    display: none;
  }
  .key-tag :global(button.tag-action) {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.625rem;
    min-height: 2.75rem;
    padding-inline: 0.875rem;
    border: 1px solid var(--border);
    border-radius: var(--button-radius-compact);
    color: var(--foreground);
    font-size: 0.875rem;
    font-weight: 500;
    white-space: nowrap;
    transition: background-color 120ms;
  }
  .key-tag :global(.tag-action:enabled:hover) {
    background: var(--accent);
  }
  .key-tag :global(button.tag-action.lead) {
    border-color: transparent;
    background: var(--foreground);
    color: var(--background);
    font-weight: 600;
  }
  .key-tag :global(.tag-action.lead:enabled:hover) {
    background: color-mix(in oklab, var(--foreground), var(--background) 12%);
  }
  @container keyrings (max-width: 34rem) {
    .membership-actions {
      flex: 1;
    }
    .key-tag :global(button.tag-action) {
      flex: 1;
    }
  }
  .key-tag :global(.tag-action:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .key-tag :global(.tag-action:disabled) {
    opacity: 0.55;
  }
  .keyring-options summary {
    width: fit-content;
    min-height: 2.75rem;
    cursor: pointer;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
  }
  .keyring-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 1rem;
  }
  .key-tag :global(.tag-link) {
    min-height: 2.75rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .key-tag :global(.tag-link:enabled:hover) {
    color: var(--foreground);
  }
</style>
