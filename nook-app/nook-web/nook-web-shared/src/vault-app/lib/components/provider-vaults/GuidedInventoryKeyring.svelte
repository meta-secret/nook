<script lang="ts">
  import { ChevronDown, KeyRound } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    IdentityDecisionText,
    type PlannedDecision,
  } from './identity-plan.svelte'
  import { recoverableWithPassphrase } from './setup-identity-offer'

  let {
    vault,
    choice,
    disabled,
    onDecide,
    onCheck,
    children,
  }: {
    vault: VaultState
    choice: PlannedDecision['choice']
    disabled: boolean
    onDecide: (pick: PlannedDecision) => Promise<void>
    onCheck: (choice: PlannedDecision['choice']) => Promise<void>
    children: Snippet
  } = $props()
  const text = $derived(new IdentityDecisionText(vault))
  const publicId = $derived(
    choice.identity.words.join('-') || choice.identity.shortId,
  )
  const name = $derived(
    choice.identity.name.state === 'named' ? choice.identity.name.name : '',
  )
  const headingId = $props.id()
  const continuation = $derived.by((): PlannedDecision | false =>
    choice.setup.kind === 'continue'
      ? { choice, decision: choice.setup.decision }
      : false,
  )
  const standing = $derived(
    choice.setup.kind === 'inUse'
      ? vault.t(I18N_KEYS.FirstRunIdentityInUse)
      : text.standing(choice),
  )

  function decide(decision: PlannedDecision['decision']): void {
    const pick: PlannedDecision = { choice, decision }
    void onDecide(pick)
  }
</script>

<details
  data-testid="setup-identity"
  data-identity-id={choice.identity.identityId}
  data-setup={choice.setup.kind}
>
  <summary data-testid="inventory-keyring-toggle">
    <KeyRound size={17} aria-hidden="true" />
    <span class="identity">
      {#if name && name !== publicId}
        <strong data-testid="provider-vault-identity">{name}</strong>
      {/if}
      <span
        class="identity-id"
        data-testid="inventory-keyring-id"
        title={choice.identity.identityId}
      >
        <span class="sr-only"
          >{vault.t(I18N_KEYS.WorkspaceFingerprintLabel)}
        </span>{publicId}
      </span>
    </span>
    <ChevronDown size={16} class="chevron" aria-hidden="true" />
  </summary>
  <div class="keyring-details">
    <p class="standing" id={headingId} data-testid="provider-identity-standing">
      {standing}
    </p>
    {@render children()}
    <div class="keyring-actions">
      {#if continuation}
        {@const pick = continuation}
        <button
          type="button"
          class="device-setup-secondary"
          {disabled}
          data-testid="setup-identity-continue"
          onclick={() => void onDecide(pick)}>{text.decision(pick)}</button
        >
      {:else if choice.setup.kind === 'requestToJoin'}
        <button
          type="button"
          class="device-setup-secondary"
          {disabled}
          data-testid="setup-identity-join"
          onclick={() => decide('askToJoin')}
          >{vault.t(I18N_KEYS.FirstRunIdentityJoin)}</button
        >
      {:else if choice.setup.kind === 'waiting'}
        <button
          type="button"
          class="device-setup-secondary"
          {disabled}
          aria-describedby={headingId}
          data-testid="setup-identity-check"
          onclick={() => decide('finishJoining')}
          >{vault.t(I18N_KEYS.FirstRunJoinCheck)}</button
        >
      {/if}
      {#if recoverableWithPassphrase(choice)}
        <button
          type="button"
          class="device-setup-secondary"
          {disabled}
          data-testid="setup-identity-recover"
          onclick={() => decide('recoverWithPassphrase')}
          >{vault.t(I18N_KEYS.RecoveryPassphraseRecoverAction)}</button
        >
      {/if}
      {#if choice.passkey_check === 'Available'}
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
  </div>
</details>

<style>
  details {
    border-bottom: 1px solid var(--setup-rule);
  }
  summary {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.65rem;
    padding: 0.55rem 0.25rem;
    min-height: 44px;
    cursor: pointer;
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary:hover {
    color: var(--setup-ink);
    background: var(--setup-action);
  }
  summary:focus-visible {
    outline: 2px solid var(--setup-signal);
    outline-offset: 2px;
  }
  .identity {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.1rem 0.7rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .identity-id {
    color: var(--setup-quiet);
    font: 0.78rem/1.4 var(--font-mono);
  }
  details[open] > summary :global(.chevron) {
    transform: rotate(180deg);
  }
  .keyring-details {
    margin-inline-start: 1.95rem;
    padding-bottom: 0.55rem;
  }
  .standing {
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
