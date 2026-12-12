<!--
The identities a provider holds, one card each. Passkeys and devices belong
to identities, so the identity is the only thing the user decides about:
its card says whether it opens here and offers what Rust allows doing with
it. Each available action has a button, in the order Rust supplies.
-->
<script lang="ts">
  import {
    Fingerprint,
    MonitorSmartphone,
    RefreshCw,
    ScrollText,
  } from '@lucide/svelte'
  import { onDestroy } from 'svelte'
  import PasskeyAuthOverlay from '$lib/components/PasskeyAuthOverlay.svelte'
  import type { IdentityDecision, ProviderIdentityChoice } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import KeyringDetails from './KeyringDetails.svelte'
  import IdentityCardHeader from '$lib/components/provider-vaults/IdentityCardHeader.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    IdentityDecisionText,
    repeatedIdentityNames,
    IdentityRunKind,
    type CompactIdentityCard,
    type IdentityPick,
    type IdentityRun,
    type PlannedDecision,
  } from '$lib/components/provider-vaults/identity-plan.svelte'

  let {
    vault,
    choices,
    guided = false,
    run,
    disabled,
    checking,
    onDecide,
    onFindPasskey,
    compact,
  }: {
    vault: VaultState
    guided?: boolean
    choices: readonly ProviderIdentityChoice[]
    /** The decision that runs now, if one does. */
    run: IdentityRun
    /** True while a decision or another action runs. */
    disabled: boolean
    /** True while a passkey check runs. */
    checking: boolean
    /** Run one way in for its identity, at once. */
    onDecide: (entry: PlannedDecision) => void | Promise<void>
    /** Check which listed identity a passkey opens; changes nothing. */
    onFindPasskey: (choice: ProviderIdentityChoice) => void | Promise<void>
    compact?: CompactIdentityCard
  } = $props()

  const receiverNames = $derived(guided ? repeatedIdentityNames(choices) : false)

  const text = $derived(new IdentityDecisionText(vault))

  let pendingOpen = $state.raw<PlannedDecision | false>(false)
  onDestroy(() => {
    pendingOpen = false
  })

  function decide(entry: PlannedDecision): void {
    if (
      !vault.deviceProtectionReady &&
      (entry.decision === 'finishJoining' ||
        entry.decision === 'addWithPasskeyInUse')
    ) {
      pendingOpen = entry
      return
    }
    void onDecide(entry)
  }

  function openAfterUnlock(): void {
    const entry = pendingOpen
    pendingOpen = false
    if (entry && vault.deviceProtectionReady) void onDecide(entry)
  }

  function decisionsLabel(choice: ProviderIdentityChoice): string {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesDecisionsLabel,
      replacements: { identity: text.name(choice) },
    }
    return vault.t(request)
  }

  function running(pick: IdentityPick): boolean {
    switch (run.kind) {
      case IdentityRunKind.Idle:
        return false
      case IdentityRunKind.Running:
        return (
          run.pick.identityId === pick.identityId &&
          run.pick.decision === pick.decision
        )
    }
  }
</script>

<!-- What a way in uses: a passkey, written-down words, or a device. -->
{#snippet decisionIcon(decision: IdentityDecision)}
  {#if decision === 'recoverWithPassphrase'}
    <ScrollText class="size-4" />
  {:else if decision === 'askToJoin' || decision === 'finishJoining'}
    <MonitorSmartphone class="size-4" />
  {:else}
    <Fingerprint class="size-4" />
  {/if}
{/snippet}

{#if pendingOpen}
  <PasskeyAuthOverlay
    {vault}
    initializeSession={false}
    onProtectionReady={openAfterUnlock}
    onDismiss={() => {
      pendingOpen = false
    }}
  />
{/if}

<div class="space-y-3" data-testid="provider-identity-list">
  {#each choices as choice (choice.identity.identityId)}
    {@const standing = choice.standing}
    <section
      class={guided ? 'receiver-keyring' : 'nk-frame space-y-3 px-4 py-3'}
      data-testid="provider-identity"
      data-identity-id={choice.identity.identityId}
      data-store-ids={choice.vaults.map((summary) => summary.storeId).join(' ')}
      data-standing={standing.kind}
    >
      <IdentityCardHeader {vault} {choice} {receiverNames} compact={!!compact} />
      {#if choice.decisions.length > 0}
        <div
          class="flex flex-wrap items-center gap-2"
          role="group"
          aria-label={decisionsLabel(choice)}
          data-testid="provider-identity-decisions"
        >
          {#each choice.decisions as decision, index (decision)}
            {@const pick: IdentityPick = {
              identityId: choice.identity.identityId,
              decision,
            }}
            {@const entry: PlannedDecision = { choice, decision }}
            <Button
              type="button"
              size={compact ? 'default' : 'sm'}
              variant={index === 0 && !guided ? 'default' : 'outline'}
              class={compact
                ? 'h-auto min-h-10 flex-auto whitespace-normal'
                : ''}
              title={text.detail(entry)}
              data-testid="provider-identity-decision"
              data-decision={decision}
              data-lead={index === 0}
              disabled={disabled || !!pendingOpen}
              onclick={() => decide(entry)}
            >
              {#if running(pick)}
                <RefreshCw class="size-4 animate-spin" aria-hidden="true" />
              {:else}
                {@render decisionIcon(decision)}
              {/if}
              {text.decision(entry)}
            </Button>
          {/each}
        </div>
      {/if}
      {#if !compact && choice.passkey_check === 'Available'}
        <button
          type="button"
          class="text-xs text-muted-foreground underline underline-offset-4 hover:text-foreground disabled:opacity-60"
          title={vault.t(I18N_KEYS.ProviderVaultsDeviceHint)}
          data-testid="provider-identity-find-passkey"
          disabled={disabled || checking || !!pendingOpen}
          onclick={() => void onFindPasskey(choice)}
        >
          {checking
            ? vault.t(I18N_KEYS.AccessCheckChecking)
            : vault.t(I18N_KEYS.AccessCheckWhichPasskey)}
        </button>
      {/if}
      {@render compact?.reveal(choice)}
      <KeyringDetails
        {vault}
        devices={choice.details.devices}
        vaults={choice.details.vaults}
      />
    </section>
  {/each}
</div>
