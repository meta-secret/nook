<script lang="ts">
  import type { ProviderKeyringDetails } from '$app-wasm'
  import { I18N_KEYS, type I18nKey } from '../../../../generated/i18n-keys'
  import { DeviceIdLabel } from '$lib/components/settings/device-id-label'
  import type { VaultState } from '$lib/vault.svelte'

  type Listed = Extract<ProviderKeyringDetails['devices'], { state: 'Listed' }>
  type Device = Listed['creator_device']
  type Platform = Extract<Device, { state: 'Observed' }>['platform']
  let {
    vault,
    member,
    device,
  }: {
    vault: VaultState
    member: Listed['creator'] | false
    device: Device
  } = $props()

  function memberName(actor: Listed['creator']): string {
    const request: ConstructorParameters<typeof DeviceIdLabel>[0] = {
      value: actor.app_id,
      head: 6,
      tail: 4,
    }
    return (
      actor.label.trim() ||
      vault.t(DeviceIdLabel.message(new DeviceIdLabel(request).text))
    )
  }

  const platform: Record<Platform, I18nKey> = {
    android: I18N_KEYS.ProviderVaultsPlatformAndroid,
    'apple-mobile': I18N_KEYS.ProviderVaultsPlatformAppleMobile,
    'mac-os': I18N_KEYS.ProviderVaultsPlatformMacOs,
    windows: I18N_KEYS.ProviderVaultsPlatformWindows,
    linux: I18N_KEYS.ProviderVaultsPlatformLinux,
    unknown: I18N_KEYS.DevicesCardUnknownOs,
    other: I18N_KEYS.ProviderVaultsPlatformOther,
  }
</script>

{#if member}
  <bdi>{memberName(member)}</bdi>
{:else}
  {vault.t(I18N_KEYS.ProviderVaultsUnknownDevice)}
{/if}
{#if device.state === 'Observed'}
  · {vault.t(platform[device.platform])}
{:else if device.state === 'Unreadable'}
  <span class="text-warning"
    >{vault.t(I18N_KEYS.ProviderVaultsDeviceUnreadable)}</span
  >
{/if}
