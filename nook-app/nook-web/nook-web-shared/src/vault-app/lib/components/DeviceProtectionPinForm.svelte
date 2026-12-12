<script lang="ts">
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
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
  const field = $derived(onboarding ? 'setup' : 'rounded')

  function submit(event: SubmitEvent): void {
    event.preventDefault()
    if (vault.isVerifying) return
    const entry: DeviceProtectionPinEntry = { pin, confirmPin }
    pin = ''
    confirmPin = ''
    void onSubmit(entry)
  }
</script>

<form class="grid gap-3" onsubmit={submit}>
  <div class="space-y-2">
    <Label variant="block" for="device-protection-pin"
      >{vault.t(I18N_KEYS.DeviceProtectionPinLabel)}</Label
    >
    <Input
      id="device-protection-pin"
      variant={field}
      class="w-full"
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
      <Label
        variant="block"
        for="device-protection-pin-confirm"
        >{vault.t(I18N_KEYS.DeviceProtectionPinConfirmLabel)}</Label
      >
      <Input
        id="device-protection-pin-confirm"
        variant={field}
        class="w-full"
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
