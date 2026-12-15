<script lang="ts">
  import { KeyRound, UserPlus } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { StorageProvider } from '$lib/auth/providers'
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
    driveMounts: StorageProvider[]
    disabled: boolean
    isGenerating: boolean
    localError: string
    issueDrive: (id: string) => Promise<void>
    chooseLink: (share: boolean) => void
  } = $props()
</script>

<div class="grid min-w-0 gap-3" data-testid="drive-invite-options">
  <p>{vault.t(I18N_KEYS.AddDeviceDrivePrivate)}</p>
  <p class="text-sm text-muted-foreground">
    {vault.t(I18N_KEYS.AddDeviceDriveReplacement)}
  </p>
  {#each driveMounts as { id, provider } (id)}
    {#if provider.type === 'oauth-file' && provider.preset === 'google-drive'}
      {#if provider.account.state === 'email'}
        <div class="grid gap-2">
          <strong class="break-all text-sm">{provider.account.email}</strong>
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
      onclick={() => chooseLink(true)}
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
      onclick={() => chooseLink(false)}
    >
      {vault.t(I18N_KEYS.AddDeviceOtherWays)}
    </Button>
  </div>
</div>
