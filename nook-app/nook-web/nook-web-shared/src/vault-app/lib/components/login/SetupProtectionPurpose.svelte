<script lang="ts">
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const purpose = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.Passkey:
        return vault.t(I18N_KEYS.FirstRunGuideProtectPurpose)
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Pin:
        return vault.t(I18N_KEYS.FirstRunGuideProtectPinPurpose)
      case DeviceProtectionStatus.Error:
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Unlocked:
        return ''
    }
  })
</script>

{#if purpose}<p>{purpose}</p>{/if}
