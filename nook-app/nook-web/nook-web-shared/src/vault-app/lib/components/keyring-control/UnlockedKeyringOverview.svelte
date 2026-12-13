<!--
The overview of a keyring unlocked while none of its vaults is open, beside
its card on the hub. Its pages open in place of the hub; Vaults has none to
list, so it offers New vault on the card instead.
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import type { NookKeyringHealth } from '$app-wasm'
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringPages } from '$lib/vault/keyring-pages'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import KeyringOverviewPanel from './KeyringOverviewPanel.svelte'

  let {
    vault,
    health,
    onNewVault,
    onSetupCloud,
  }: {
    vault: VaultState
    health: NookKeyringHealth
    onNewVault: () => void
    onSetupCloud?: () => void
  } = $props()

  const pages = new KeyringPages(untrack(() => vault))

  function open(section: WorkspaceSection): void {
    if (section !== WorkspaceSection.Vaults) {
      pages.show(section)
      return
    }
    pages.show(WorkspaceSection.Keyrings)
    onNewVault()
  }
</script>

<KeyringOverviewPanel
  {vault}
  {health}
  onOpen={open}
  onAddSyncProvider={() => pages.addSyncProvider()}
  {...onSetupCloud ? { onSetupCloud } : {}}
  onClose={() => pages.show(WorkspaceSection.Keyrings)}
/>
