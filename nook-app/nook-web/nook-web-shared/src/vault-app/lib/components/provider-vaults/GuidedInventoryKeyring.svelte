<script lang="ts">
  import {
    ArrowRight,
    ChevronDown,
    Fingerprint,
    LoaderCircle,
    RefreshCw,
    Send,
    Vault,
  } from '@lucide/svelte'
  import GuidedInventoryVaults from './GuidedInventoryVaults.svelte'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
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

  type TagStatus = 'ready' | 'requested' | 'notJoined' | 'none'
  const tagStatus = $derived.by((): TagStatus => {
    if (usable || (continuation && !discovering)) return 'ready'
    if (waiting) return 'requested'
    if (canRequest) return 'notJoined'
    return 'none'
  })
  const statusKey: Record<Exclude<TagStatus, 'none'>, I18nKey> = {
    ready: I18N_KEYS.CloudInventoryStatusReady,
    requested: I18N_KEYS.CloudInventoryStatusRequested,
    notJoined: I18N_KEYS.CloudInventoryStatusNotJoined,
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
    class="identity-id"
    class:primary={idFirst}
    data-testid="inventory-keyring-id"
    title={choice.identity.identityId}
  >
    {#if !idFirst}<span class="nk-fingerprint-label"
        >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}</span
      >{:else}<span class="sr-only"
        >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}
      </span>{/if}{publicId}
  </span>
{/snippet}

{#snippet useKeyring()}
  <button
    type="button"
    class="tag-action lead"
    disabled={disabled || opening}
    aria-busy={opening}
    data-testid="setup-identity-continue"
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
      <span>{vault.t(I18N_KEYS.CloudInventoryAddKeyring)}</span>
      <ArrowRight size={16} aria-hidden="true" />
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
        class="tag-link"
        {disabled}
        data-testid="setup-identity-recover"
        onclick={() => decide('recoverWithPassphrase')}
        >{vault.t(I18N_KEYS.RecoveryPassphraseRecoverAction)}</button
      >
    {/if}
    {#if checkPasskey}
      <button
        type="button"
        class="tag-link"
        {disabled}
        data-testid="inventory-check-access"
        onclick={() => void onCheck(choice)}
        >{vault.t(I18N_KEYS.AccessCheckEntryLink)}</button
      >
    {/if}
  </div>
{/snippet}

<article
  class="key-tag nk-frame-keytag nk-frame-interactive"
  class:ready={tagStatus === 'ready'}
  data-testid="setup-identity"
  data-identity-id={choice.identity.identityId}
  data-setup={choice.setup.kind}
>
  <div class="tag-body">
    <div class="tag-top">
      <span class="relative inline-flex flex-none" aria-hidden="true">
        <span class="nk-monogram">{monogram}</span>
        <span class="nk-key-badge"><Fingerprint class="size-3" /></span>
      </span>
      {#if tagStatus !== 'none'}
        <span class="tag-status" data-status={tagStatus}
          >{vault.t(statusKey[tagStatus])}</span
        >
      {/if}
    </div>
    <span class="identity">
      {#if idFirst}{@render identifier()}{/if}
      {#if showName}
        <span class:primary={!idFirst} data-testid="provider-vault-identity"
          >{name}</span
        >
      {/if}
      {#if !idFirst}{@render identifier()}{/if}
    </span>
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
    <button
      type="button"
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
    </button>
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
  <div class="membership-actions">
    {#if usable}
      {@render useKeyring()}
    {:else if continuation && !discovering}
      {@const pick = continuation}
      <button
        type="button"
        class="tag-action lead"
        {disabled}
        data-testid="setup-identity-continue"
        onclick={() => void onDecide(pick)}
      >
        <span>{text.decision(pick)}</span>
        <ArrowRight size={16} aria-hidden="true" />
      </button>
    {/if}
    {#if waiting}
      <button
        type="button"
        class="tag-action"
        {disabled}
        aria-describedby={headingId}
        data-testid="setup-identity-check"
        onclick={() => decide('finishJoining')}
      >
        <span>{vault.t(I18N_KEYS.CloudInventoryCheckJoin)}</span>
        <RefreshCw size={15} aria-hidden="true" />
      </button>
    {:else if canRequest}
      <button
        type="button"
        class="tag-action"
        {disabled}
        {...discovering ? { 'aria-describedby': headingId } : {}}
        data-testid="setup-identity-join"
        onclick={() => decide('askToJoin')}
      >
        <span>{vault.t(I18N_KEYS.CloudInventoryRequestJoin)}</span>
        <Send size={15} aria-hidden="true" />
      </button>
    {/if}
  </div>
</article>

<style>
  .key-tag {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .key-tag.ready {
    --nk-edge: color-mix(in oklab, var(--primary) 55%, var(--border));
  }
  .tag-body {
    display: grid;
    flex: 1;
    align-content: start;
    gap: 0.75rem;
    padding: 1rem 1rem 0.875rem;
    min-width: 0;
  }
  .tag-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    padding-inline-end: 1.25rem;
  }
  .tag-status {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    min-width: 0;
    text-align: end;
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
    color: var(--success);
  }
  .tag-status[data-status='ready']::before,
  .tag-status[data-status='requested']::before {
    background: currentColor;
  }
  .tag-status[data-status='requested'] {
    color: var(--setup-emphasis, #fc6701);
  }
  .identity {
    display: grid;
    gap: 0.3rem;
    min-width: 0;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .identity .primary {
    color: var(--foreground);
    font-size: 1.0625rem;
    font-weight: 600;
  }
  .identity-id {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font: 0.75rem var(--font-mono);
  }
  .identity .identity-id.primary {
    display: block;
    font: 600 0.9375rem var(--font-mono);
  }
  .standing {
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .vault-toggle {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    justify-self: start;
    min-height: 2rem;
    color: var(--muted-foreground);
    font: 0.75rem var(--font-mono);
  }
  .vault-toggle:enabled:hover {
    color: var(--foreground);
  }
  .vault-toggle:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .vault-count {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }
  .vault-toggle :global(.chevron) {
    transition: transform 150ms;
  }
  .vault-toggle[aria-expanded='true'] :global(.chevron) {
    transform: rotate(180deg);
  }
  .membership-actions {
    display: grid;
    margin: 0 1px 1px;
  }
  .membership-actions:empty {
    display: none;
  }
  .tag-action {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    min-height: 2.75rem;
    padding-inline: 1rem;
    border-top: 1px solid var(--border);
    color: var(--foreground);
    font-size: 0.875rem;
    font-weight: 500;
    text-align: start;
    transition: background-color 120ms;
  }
  .tag-action:enabled:hover {
    background: var(--accent);
  }
  .tag-action.lead {
    border-top-color: transparent;
    background: var(--primary);
    color: var(--primary-foreground);
    font-weight: 600;
  }
  .tag-action.lead:enabled:hover {
    background: color-mix(in oklab, var(--primary), var(--foreground) 12%);
  }
  .tag-action + :global(.tag-action) {
    border-top: 1px solid var(--border);
  }
  .tag-action:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -3px;
  }
  .tag-action:disabled {
    opacity: 0.55;
  }
  .keyring-options summary {
    width: fit-content;
    min-height: 2rem;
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
  .tag-link {
    min-height: 2rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .tag-link:enabled:hover {
    color: var(--foreground);
  }
</style>
