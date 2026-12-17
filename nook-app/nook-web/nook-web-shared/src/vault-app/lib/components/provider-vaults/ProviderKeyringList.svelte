<!--
The keyrings a provider holds, one card each. Passkeys and devices belong
to keyrings, so the keyring is the only thing the user decides about:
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
  import type { KeyringDecision, ProviderKeyringChoice } from '$app-wasm'
  import { Button } from '$lib/components/ui/button'
  import KeyringDetails from './KeyringDetails.svelte'
  import KeyringCardHeader from '$lib/components/provider-vaults/KeyringCardHeader.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringDecisionText,
    repeatedKeyringNames,
    KeyringRunKind,
    type CompactKeyringCard,
    type KeyringPick,
    type KeyringRun,
    type PlannedDecision,
  } from '$lib/components/provider-vaults/keyring-plan.svelte'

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
    choices: readonly ProviderKeyringChoice[]
    /** The decision that runs now, if one does. */
    run: KeyringRun
    /** True while a decision or another action runs. */
    disabled: boolean
    /** True while a passkey check runs. */
    checking: boolean
    /** Run one way in for its keyring, at once. */
    onDecide: (entry: PlannedDecision) => void | Promise<void>
    /** Check which listed keyring a passkey opens; changes nothing. */
    onFindPasskey: (choice: ProviderKeyringChoice) => void | Promise<void>
    compact?: CompactKeyringCard
  } = $props()

  const receiverNames = $derived(guided ? repeatedKeyringNames(choices) : false)

  const text = $derived(new KeyringDecisionText(vault))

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

  function decisionsLabel(choice: ProviderKeyringChoice): string {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.ProviderIdentitiesDecisionsLabel,
      replacements: { identity: text.name(choice) },
    }
    return vault.t(request)
  }

  function running(pick: KeyringPick): boolean {
    switch (run.kind) {
      case KeyringRunKind.Idle:
        return false
      case KeyringRunKind.Running:
        return (
          run.pick.keyringId === pick.keyringId &&
          run.pick.decision === pick.decision
        )
    }
  }
</script>

<!-- What a way in uses: a passkey, written-down words, or a device. -->
{#snippet decisionIcon(decision: KeyringDecision)}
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

<div class="space-y-3" data-testid="provider-keyring-list">
  {#each choices as choice (choice.keyring.keyringId)}
    {@const standing = choice.standing}
    <section
      class={guided ? 'receiver-keyring' : 'space-y-3 rounded-[var(--button-radius-compact)] bg-card px-4 py-3'}
      data-testid="provider-keyring"
      data-keyring-id={choice.keyring.keyringId}
      data-store-ids={choice.vaults.map((summary) => summary.storeId).join(' ')}
      data-standing={standing.kind}
    >
      <KeyringCardHeader {vault} {choice} {receiverNames} compact={!!compact} />
      {#if choice.decisions.length > 0}
        <div
          class={guided ? "grid min-w-0 gap-2" : "flex flex-wrap items-center gap-2"}
          role="group"
          aria-label={decisionsLabel(choice)}
          data-testid="provider-keyring-decisions"
        >
          {#each choice.decisions as decision, index (decision)}
            {@const pick: KeyringPick = {
              keyringId: choice.keyring.keyringId,
              decision,
            }}
            {@const entry: PlannedDecision = { choice, decision }}
            <Button
              type="button"
              size={guided || compact ? 'default' : 'sm'}
              variant={guided ? 'plain' : index === 0 ? 'default' : 'outline'}
              class={guided
                ? 'flex min-h-11 w-full items-center gap-3 rounded-[var(--button-radius-compact)] bg-[var(--recess)] px-3 py-3 text-start font-medium hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring [&_svg]:shrink-0 [&_svg]:text-foreground'
                : compact ? 'h-auto min-h-10 flex-auto whitespace-normal' : ''}
              title={text.detail(entry)}
              data-testid="provider-keyring-decision"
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
        <Button
          variant="muted-link"
          title={vault.t(I18N_KEYS.ProviderVaultsDeviceHint)}
          data-testid="provider-keyring-find-passkey"
          disabled={disabled || checking || !!pendingOpen}
          onclick={() => void onFindPasskey(choice)}
        >
          {checking
            ? vault.t(I18N_KEYS.AccessCheckChecking)
            : vault.t(I18N_KEYS.AccessCheckWhichPasskey)}
        </Button>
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
