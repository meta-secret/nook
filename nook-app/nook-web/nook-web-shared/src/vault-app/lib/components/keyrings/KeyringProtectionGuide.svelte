<!-- The import chooser is local to the visible checklist. Reopening the
     checklist starts with its actions, never a previous list of vaults. -->
<script lang="ts">
  import { ChevronRight, FolderKey } from '@lucide/svelte'
  import type { NookKeyringHealth, NookKeyringNextStep } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    localizeProviderLabel,
    localizedProviderStorageDetail,
  } from '$lib/auth/providers'
  import { focusAfterRender } from '../login/focus-after-render'
  import type { KeyringCardView, KeyringVaultRow } from './keyring-card-model'
  import { ImportChooser } from './keyring-card-panel'
  import KeyringProtectionPanel from './KeyringProtectionPanel.svelte'

  let {
    vault,
    card,
    health,
    busy,
    canImport,
    importTargets,
    onAction,
    onImport,
    onClose,
  }: {
    vault: VaultState
    card: KeyringCardView
    health: NookKeyringHealth
    busy: boolean
    canImport: boolean
    importTargets: readonly KeyringVaultRow[]
    onAction: (action: NookKeyringNextStep) => void
    onImport: (row: KeyringVaultRow) => Promise<void>
    onClose: () => void
  } = $props()

  const chooserId = $props.id()
  let chooser = $state<ImportChooser>(ImportChooser.Closed)

  /** Where the open keyring syncs, named on its done sync step. */
  const syncSummary = $derived(
    vault.keyringControl.mounts
      .map((mount) => {
        const title: Parameters<typeof localizeProviderLabel>[0] = {
          label: mount.label,
          t: vault.t,
        }
        const detail: Parameters<typeof localizedProviderStorageDetail>[0] =
          { provider: mount, t: vault.t }
        return [
          localizeProviderLabel(title),
          localizedProviderStorageDetail(detail),
        ]
          .filter(Boolean)
          .join(' · ')
      })
      .join(', '),
  )

  function importLabel(row: KeyringVaultRow): string {
    const name = row.label.trim() || vault.t(I18N_KEYS.LoginVaultPickerUnnamed)
    const matches = card.vaults.filter(
      (other) => other.label.trim() === row.label.trim(),
    )
    switch (matches.length) {
      case 1:
        return name
      default:
        return `${name} · ${row.storeId}`
    }
  }

  function choose(row: KeyringVaultRow): void {
    chooser = ImportChooser.Closed
    void onImport(row)
  }

  function toggleChooser(): void {
    switch (chooser) {
      case ImportChooser.Closed:
        chooser = ImportChooser.Open
        void focusAfterRender(chooserId)
        return
      case ImportChooser.Open:
        chooser = ImportChooser.Closed
        return
    }
  }

  const importOptions = $derived.by(() => {
    const [first] = importTargets
    switch (importTargets.length) {
      case 0:
        return {}
      case 1:
        return {
          ...(canImport && first && {
            onImport: () => choose(first),
            importVaultName: importLabel(first),
          }),
        }
      default:
        return {
          ...(canImport && {
            onImport: toggleChooser,
            importChooser: {
              id: chooserId,
              expanded: chooser === ImportChooser.Open,
            },
          }),
        }
    }
  })
</script>

<KeyringProtectionPanel
  {vault}
  {health}
  keyringName={card.label ||
    vault.t(I18N_KEYS.WorkspaceIdentityFallback)}
  {busy}
  {syncSummary}
  {onAction}
  {onClose}
  {...importOptions}
/>
{#if canImport && chooser === ImportChooser.Open && importTargets.length > 1}
  <div
    id={chooserId}
    tabindex="-1"
    class="mt-3 grid min-w-0 gap-2"
    role="group"
    aria-labelledby={`${chooserId}-heading`}
  >
    <h3 id={`${chooserId}-heading`} class="text-sm font-medium">
      {vault.t(I18N_KEYS.ReceiverChooseVault)}
    </h3>
    {#each importTargets as row (row.storeId)}
      <Button
        variant="vault-row"
        data-testid="keyring-import-target"
        data-store-id={row.storeId}
        class="min-w-0 text-start"
        disabled={busy}
        onclick={() => choose(row)}
      >
        <FolderKey class="size-4 shrink-0" aria-hidden="true" />
        <span class="min-w-0 flex-1 wrap-anywhere">
          {importLabel(row)}
        </span>
        <ChevronRight class="size-4 shrink-0" aria-hidden="true" />
      </Button>
    {/each}
  </div>
{/if}
