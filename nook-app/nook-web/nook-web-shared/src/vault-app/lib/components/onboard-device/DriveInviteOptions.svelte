<script lang="ts">
  import { KeyRound, UserPlus } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { GoogleAccountHint } from '$lib/auth/google/oauth'
  import type { GoogleDriveProvider } from '$lib/auth/providers'
  import { DriveInviteMode } from './invite-row-state'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    driveMounts,
    disabled,
    isGenerating,
    localError,
    issueDrive,
    chooseLink,
  }: {
    vault: VaultState
    driveMounts: { id: string; provider: GoogleDriveProvider }[]
    disabled: boolean
    isGenerating: boolean
    localError: string
    issueDrive: (id: string) => Promise<void>
    chooseLink: (choice: DriveInviteMode) => void
  } = $props()
</script>

<div class="grid min-w-0 gap-3" data-testid="drive-invite-options">
  <p>{vault.t(I18N_KEYS.AddDeviceDrivePrivate)}</p>
  <p class="text-sm text-muted-foreground">
    {vault.t(I18N_KEYS.AddDeviceDriveReplacement)}
  </p>
  {#each driveMounts as { id, provider } (id)}
    {@const email = GoogleAccountHint.of(provider.account)}
    {#if email}
      <div class="grid gap-2">
        <strong class="break-all text-sm">{email}</strong>
        <Button
          type="button"
          class="device-setup-primary min-h-11"
          data-testid="drive-add-my-device"
          {disabled}
          onclick={() => issueDrive(id)}
        >
          <KeyRound size={16} aria-hidden="true" />
          {vault.t(I18N_KEYS.AddDeviceMyDevice)}
        </Button>
      </div>
    {:else}
      <p role="status">{vault.t(I18N_KEYS.AuthorizedAccountsSignInRequired)}</p>
    {/if}
  {/each}
  {#if isGenerating}
    <p role="status">{vault.t(I18N_KEYS.OnboardDeviceGenerating)}</p>
  {/if}
  {#if localError}
    <p role="alert" class="text-sm text-destructive" data-testid="onboard-error">
      {localError}
    </p>
  {/if}
  <div class="flex flex-wrap items-center justify-between gap-x-4">
    <Button
      type="button"
      variant="setup-secondary"
      class="inline-flex min-h-11 items-center gap-2"
      data-testid="drive-share-person"
      {disabled}
      onclick={() => chooseLink(DriveInviteMode.Share)}
    >
      <UserPlus size={16} aria-hidden="true" />
      {vault.t(I18N_KEYS.AddDeviceSharePerson)}
    </Button>
    <Button
      type="button"
      variant="setup-secondary"
      class="min-h-11"
      data-testid="drive-other-ways"
      {disabled}
      onclick={() => chooseLink(DriveInviteMode.Manual)}
    >
      {vault.t(I18N_KEYS.AddDeviceOtherWays)}
    </Button>
  </div>
</div>
