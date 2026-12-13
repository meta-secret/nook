<!--
Devices asking to join this keyring, written into its log by a browser
that found the keyring on a sync provider and could not open it. A member
approves a device it recognizes, which gives it every vault of the keyring,
or denies it. Rust lists only requests this installation can answer.
-->
<script lang="ts">
  import { DeviceIdLabel } from "$lib/components/settings/device-id-label";
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Check, UserPlus, X } from '@lucide/svelte'
  import type { KeyringJoinRequestView } from '$app-wasm'
  import ManageSection from '$lib/components/settings/ManageSection.svelte'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    KeyringJoinDecision,
    type KeyringJoinAnswer,
  } from '$lib/vault/keyring-control.svelte'

  let {
    vault,
    requests,
    isBusy,
  }: {
    vault: VaultState
    requests: KeyringJoinRequestView[]
    isBusy: boolean
  } = $props()

  const dateFormat = $derived.by(() => {
    const options: ConstructorParameters<typeof Intl.DateTimeFormat>[1] = {
      dateStyle: 'medium',
      timeStyle: 'short',
    }
    return new Intl.DateTimeFormat(vault.locale, options)
  })

  function requestedLine(requestedAt: string): string {
    const parsed = new Date(requestedAt)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.DevicesCardRequestedAt,
      replacements: {
        date: Number.isNaN(parsed.getTime())
          ? requestedAt
          : dateFormat.format(parsed),
      },
    }
    return vault.t(request)
  }

  function deviceName(request: KeyringJoinRequestView): string {
    return request.label.trim().length > 0
      ? request.label
      : vault.t(I18N_KEYS.IdentityControlUnnamedApp)
  }

  async function answer(request: KeyringJoinAnswer): Promise<void> {
    await vault.keyringControl.answerJoin(request)
  }
</script>

<ManageSection
  compact
  title={vault.t(I18N_KEYS.IdentityControlJoinRequestsTitle)}
  subtitle={vault.t(I18N_KEYS.IdentityControlJoinRequestsBody)}
  testId="keyring-join-requests"
>
  <ul class="nk-list">
    {#each requests as request (request.appId)}
      {@const approve: KeyringJoinAnswer = {
        appId: request.appId,
        decision: KeyringJoinDecision.Approve,
      }}
      {@const deny: KeyringJoinAnswer = {
        appId: request.appId,
        decision: KeyringJoinDecision.Deny,
      }}
      <li
        class="nk-row"
        data-testid="keyring-join-request"
        data-app-id={request.appId}
      >
        <span class="nk-tile nk-tile-sm" aria-hidden="true">
          <UserPlus class="size-4" />
        </span>
        <div class="min-w-0">
          <p class="nk-row-title text-sm">{deviceName(request)}</p>
          <p class="nk-spec mt-1 font-mono">
            {vault.t(DeviceIdLabel.message(request.appId))}
          </p>
          <p class="nk-spec mt-1">{requestedLine(request.requestedAt)}</p>
        </div>
        <div class="nk-row-actions">
          <Button
            type="button"
            size="sm"
            variant="outline"
            data-testid="keyring-join-request-deny"
            disabled={isBusy}
            onclick={() => void answer(deny)}
          >
            <X class="size-4" aria-hidden="true" />
            {vault.t(I18N_KEYS.DevicesCardDeny)}
          </Button>
          <Button
            type="button"
            size="sm"
            data-testid="keyring-join-request-approve"
            disabled={isBusy}
            onclick={() => void answer(approve)}
          >
            <Check class="size-4" aria-hidden="true" />
            {vault.t(I18N_KEYS.DevicesCardApprove)}
          </Button>
        </div>
      </li>
    {/each}
  </ul>
</ManageSection>
