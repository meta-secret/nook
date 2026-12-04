<script lang="ts">
  import { ChevronRight, KeyRound, Smartphone, Vault } from '@lucide/svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const group = $props.id()
  // The selected keyring may have several members with different protection.
  const unlockHelp = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Pin:
        return I18N_KEYS.WorkspaceUnlockHelpPin
      case DeviceProtectionStatus.Passkey:
        return I18N_KEYS.WorkspaceUnlockHelpPasskey
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Unlocked:
      case DeviceProtectionStatus.Error:
        return I18N_KEYS.WorkspaceUnlockHelpProfile
    }
  })
  const topics = $derived([
    {
      id: 'identity-unlock-help',
      icon: KeyRound,
      title: I18N_KEYS.WorkspaceUnlockHelp,
      answer: unlockHelp,
    },
    {
      id: 'identity-missing-vault-help',
      icon: Vault,
      title: I18N_KEYS.WorkspaceMissingVault,
      answer: I18N_KEYS.WorkspaceMissingVaultHint,
    },
    {
      id: 'identity-lost-device-help',
      icon: Smartphone,
      title: I18N_KEYS.WorkspaceLostDevice,
      answer: I18N_KEYS.WorkspaceLostDeviceHint,
    },
  ] as const)
</script>

<section
  class="nk-identity-card-panel nk-frame-tab min-w-0 px-3 py-3 sm:px-5 sm:py-4"
  aria-labelledby={group}
  data-testid="identity-card-locked"
>
  <h2 id={group} class="px-2 pb-2 text-lg font-semibold tracking-tight text-foreground">
    {vault.t(I18N_KEYS.WorkspaceQuickHelp)}
  </h2>
  {#each topics as topic (topic.id)}
    <details name={group} class="group border-t border-border" data-testid={topic.id}>
      <summary class="flex min-h-11 cursor-pointer list-none items-center gap-3 px-2 py-2 text-sm font-medium hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring">
        <topic.icon class="size-4 shrink-0 text-primary" aria-hidden="true" />
        <span class="min-w-0 flex-1">{vault.t(topic.title)}</span>
        <ChevronRight class="size-4 shrink-0 text-muted-foreground group-open:rotate-90" aria-hidden="true" />
      </summary>
      <p class="max-w-[64ch] pe-3 pb-4 ps-9 text-sm text-pretty text-muted-foreground">
        {vault.t(topic.answer)}
      </p>
    </details>
  {/each}
</section>
