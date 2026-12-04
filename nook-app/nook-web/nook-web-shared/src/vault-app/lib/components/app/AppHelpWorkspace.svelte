<script lang="ts">
  import { tick } from 'svelte'
  import HelpPage from '$lib/components/HelpPage.svelte'
  import VaultStatusBar from '$lib/components/VaultStatusBar.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { VaultStatusBarVariant } from '$lib/components/vault-status-bar-state'

  let {
    vault,
    appVersion,
  }: {
    vault: VaultState
    appVersion: string
  } = $props()
  async function closeHelp(): Promise<void> {
    vault.closeHelp()
    if (vault.helpOpen) return
    await tick()
    // The mobile tools menu closes when Help opens. Return to its visible trigger.
    for (const button of document.querySelectorAll<HTMLButtonElement>(
      '[data-help-return]',
    )) {
      if (button.getClientRects().length) {
        button.focus()
        break
      }
    }
  }
</script>

<div class="space-y-4">
  <HelpPage {vault} onClose={closeHelp} />
  <VaultStatusBar
    {vault}
    lastSync={vault.lastSync}
    isSyncing={vault.isSyncActivityVisible}
    successMsg={vault.successMsg}
    errorMsg={vault.errorMsg}
    {appVersion}
    {...vault.isAuthenticated ? {} : { label: 'Nook' }}
    showSyncStatus={vault.isAuthenticated}
    showStorageIcon={vault.isAuthenticated}
    variant={vault.isAuthenticated
      ? VaultStatusBarVariant.Panel
      : VaultStatusBarVariant.Quiet}
    onDismissSuccess={() => vault.dismissSuccess()}
    onDismissError={() => vault.dismissError()}
  />
</div>
