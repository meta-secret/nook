<script lang="ts">
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import type { DeviceProtectionPinEntry } from './device-protection-gate-state'

  let {
    vault,
    setup,
    onboarding,
    onSubmit,
  }: {
    vault: VaultState
    setup: boolean
    onboarding: boolean
    onSubmit: (entry: DeviceProtectionPinEntry) => Promise<void>
  } = $props()
  let pin = $state('')
  let confirmPin = $state('')
  const field = $derived(
    onboarding
      ? 'device-setup-input w-full'
      : 'w-full rounded-md border border-input bg-background px-3 py-2 text-sm outline-none focus:border-ring focus:ring-2 focus:ring-ring/30',
  )

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    if (vault.isVerifying) return
    const entry: DeviceProtectionPinEntry = { pin, confirmPin }
    await onSubmit(entry)
  }
</script>

<form class="grid gap-3" onsubmit={submit}>
  <div class="space-y-2">
    <label class="block text-sm font-medium" for="device-protection-pin"
      >{vault.t(I18N_KEYS.DeviceProtectionPinLabel)}</label
    >
    <input
      id="device-protection-pin"
      class={field}
      type="password"
      autocomplete={setup ? 'new-password' : 'current-password'}
      bind:value={pin}
      disabled={vault.isVerifying}
      data-testid={setup
        ? 'device-protection-pin-input'
        : 'device-protection-pin-unlock-input'}
    />
  </div>
  {#if setup}
    <div class="space-y-2">
      <label
        class="block text-sm font-medium"
        for="device-protection-pin-confirm"
        >{vault.t(I18N_KEYS.DeviceProtectionPinConfirmLabel)}</label
      >
      <input
        id="device-protection-pin-confirm"
        class={field}
        type="password"
        autocomplete="new-password"
        bind:value={confirmPin}
        disabled={vault.isVerifying}
        data-testid="device-protection-pin-confirm"
      />
    </div>
    <p class="text-xs text-muted-foreground">
      {vault.t(I18N_KEYS.DeviceProtectionPinSecurityNote)}
    </p>
  {/if}
  <Button
    class={onboarding ? 'device-setup-primary w-full' : 'w-full'}
    type="submit"
    disabled={vault.isVerifying}
    data-testid={setup
      ? 'device-protection-pin-setup-btn'
      : 'device-protection-pin-unlock-btn'}
  >
    {vault.t(
      vault.isVerifying
        ? onboarding
          ? I18N_KEYS.CommonLoading
          : I18N_KEYS.DeviceProtectionAuthorizing
        : setup
          ? I18N_KEYS.DeviceProtectionPinSetupAction
          : I18N_KEYS.DeviceProtectionPinUnlockAction,
    )}
  </Button>
</form>
