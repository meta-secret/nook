<script lang="ts">
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const purpose = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Passkey:
        return I18N_KEYS.FirstRunGuideProtectPurpose
      case DeviceProtectionStatus.DevicePassphrase:
        return I18N_KEYS.DeviceProtectionDevicePassphraseTitle
      case DeviceProtectionStatus.Error:
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Unlocked:
        return ''
    }
  })
</script>

{#if purpose}
  <p>{vault.t(purpose)}</p>
{/if}
