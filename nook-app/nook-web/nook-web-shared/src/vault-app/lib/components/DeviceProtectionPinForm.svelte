<script lang="ts">
  import { onDestroy } from 'svelte'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import type { DeviceProtectionPinEntry } from './device-protection-gate-state'

  let {
    vault,
    onboarding,
    onSubmit,
  }: {
    vault: VaultState
    onboarding: boolean
    onSubmit: (entry: DeviceProtectionPinEntry) => Promise<void>
  } = $props()
  let pin = $state('')
  onDestroy(() => {
    pin = ''
  })
  const field = $derived(onboarding ? 'setup' : 'rounded')

  function submit(event: SubmitEvent): void {
    event.preventDefault()
    if (vault.isVerifying) return
    const entry: DeviceProtectionPinEntry = { pin }
    pin = ''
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
      autocomplete="current-password"
      bind:value={pin}
      disabled={vault.isVerifying}
      data-testid="device-protection-pin-unlock-input"
    />
  </div>
  <Button
    class={onboarding ? 'device-setup-primary w-full' : 'w-full'}
    type="submit"
    disabled={vault.isVerifying}
    data-testid="device-protection-pin-unlock-btn"
  >
    {#if vault.isVerifying}
      {vault.t(I18N_KEYS.LoginUnlocking)}
    {:else}
      {vault.t(I18N_KEYS.DeviceProtectionPinUnlockAction)}
    {/if}
  </Button>
</form>
