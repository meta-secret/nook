<script lang="ts">
  import { Asterisk, ChevronDown, Fingerprint, Lock, LockOpen } from '@lucide/svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    busy,
    onUnlock,
  }: {
    vault: VaultState
    busy: boolean
    onUnlock: () => Promise<void>
  } = $props()

  // The keyring can have several members. Only the browser knows which
  // protection its next unlock will actually ask for.
  const method = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Pin:
        return {
          icon: Asterisk,
          action: I18N_KEYS.WorkspaceVaultPanelUnlockPin,
          help: I18N_KEYS.WorkspaceUnlockHelpPin,
        }
      case DeviceProtectionStatus.Passkey:
        return {
          icon: Fingerprint,
          action: I18N_KEYS.WorkspaceVaultPanelUnlockPasskey,
          help: I18N_KEYS.WorkspaceUnlockHelpPasskey,
        }
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Unlocked:
      case DeviceProtectionStatus.Error:
        return {
          icon: Lock,
          action: I18N_KEYS.WorkspaceUnlock,
          help: I18N_KEYS.WorkspaceUnlockHelpProfile,
        }
    }
  })
</script>

<div
  class="nk-identity-card-panel nk-frame-tab grid min-w-0 gap-3 p-4 sm:gap-4 sm:p-6 lg:px-7"
  data-testid="identity-card-locked"
>
  <div class="sr-only sm:not-sr-only sm:flex sm:items-start sm:gap-3">
    <method.icon class="mt-0.5 size-6 shrink-0 text-primary" aria-hidden="true" />
    <div class="grid min-w-0 gap-1">
      <h2 class="text-lg font-semibold tracking-tight text-foreground">
        {vault.t(I18N_KEYS.WorkspaceLockedKeyring)}
      </h2>
      <p class="text-sm text-pretty text-muted-foreground">
        {vault.t(I18N_KEYS.WorkspaceLockedKeyringHint)}
      </p>
    </div>
  </div>
  <Button
    id="identity-unlock-action"
    data-testid="identity-unlock"
    disabled={busy}
    onclick={() => void onUnlock()}
    class="h-auto min-h-11 whitespace-normal sm:ms-9 sm:justify-self-start"
  >
    <method.icon class="sm:hidden" aria-hidden="true" />
    <LockOpen class="hidden sm:block" aria-hidden="true" />
    {vault.t(method.action)}
  </Button>
  <details class="group border-t border-border pt-2" data-testid="identity-unlock-help">
    <summary class="flex min-h-9 cursor-pointer list-none items-center justify-between gap-2 text-sm font-medium text-muted-foreground hover:text-foreground">
      {vault.t(I18N_KEYS.WorkspaceUnlockHelp)}
      <ChevronDown class="size-4 shrink-0 group-open:rotate-180" aria-hidden="true" />
    </summary>
    <p class="max-w-[60ch] pt-1 text-sm text-pretty text-muted-foreground">
      {vault.t(method.help)}
    </p>
  </details>
</div>
