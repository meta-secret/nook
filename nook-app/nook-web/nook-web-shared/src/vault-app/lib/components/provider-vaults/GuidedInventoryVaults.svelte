<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { PlannedDecision } from './identity-plan.svelte'
  type ProviderIdentityChoice = PlannedDecision['choice']
  type ProviderVaultSummary = ProviderIdentityChoice['vaults'][number]

  let {
    vault,
    choice,
    disabled,
    standing,
    canOpen,
    onOpen,
  }: {
    vault: VaultState
    choice: ProviderIdentityChoice
    disabled: boolean
    standing: string
    canOpen: (row: ProviderVaultSummary) => boolean
    onOpen: (row: ProviderVaultSummary) => void
  } = $props()

  const linkedOnly = $derived(
    choice.details.vaults.filter(
      (link) => !choice.vaults.some((row) => row.storeId === link.store_id),
    ),
  )
  function access(row: ProviderVaultSummary): string {
    switch (row.access.state) {
      case 'syncs':
        return vault.t(I18N_KEYS.CloudInventorySyncs)
      case 'granted':
        return vault.t(I18N_KEYS.CloudInventoryGranted)
      case 'requested':
        return vault.t(I18N_KEYS.AccessCheckIdentityRequested)
      case 'unchecked':
        return vault.t(I18N_KEYS.CloudInventoryUnchecked)
      case 'otherIdentityHere': {
        const label: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.AccessCheckIdentityOtherHere,
          replacements: { identity: row.access.identityLabel },
        }
        return vault.t(label)
      }
      case 'locked':
        return vault.t(I18N_KEYS.WorkspaceStatusLocked)
    }
  }
</script>

<div class="inventory-vaults" data-testid="provider-keyring-vaults">
  {#if choice.vaults.length || linkedOnly.length}
    <ul class="vault-list">
      {#each choice.vaults as row (row.storeId)}
        {@const opens = canOpen(row)}
        {@const status = opens ? '' : access(row)}
        {@const name = row.name.state === 'named' ? row.name.name : row.shortId}
        <li
          class="flex min-w-0 flex-wrap items-center justify-between gap-x-3 py-2"
          data-testid="inventory-vault"
          data-store-id={row.storeId}
          data-access={row.access.state}
        >
          <div class="min-w-0 break-words">
            <p class="font-medium">
              {name}
            </p>
            {#if status && status !== standing}<p
                class="text-sm text-muted-foreground"
              >
                {status}
              </p>{/if}
          </div>
          {#if opens}
            <button
              type="button"
              class="device-setup-secondary"
              data-testid="inventory-open-vault"
              {disabled}
              onclick={() => onOpen(row)}
              >{vault.t(I18N_KEYS.WorkspaceVaultPanelOpen)}
              <span class="sr-only"> · {name}</span></button
            >
          {/if}
        </li>
      {/each}
      {#each linkedOnly as link (link.store_id)}
        <li
          class="min-w-0 break-words py-2"
          data-testid="inventory-linked-vault"
        >
          <p>{link.name.state === 'named' ? link.name.name : link.store_id}</p>
          <p class="text-sm text-muted-foreground">
            {vault.t(I18N_KEYS.CloudInventoryLinkedOnly)}
          </p>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="text-sm text-muted-foreground">
      {vault.t(I18N_KEYS.ProviderVaultsNoLinkedVaults)}
    </p>
  {/if}
</div>

<style>
  .vault-list {
    border-block: 1px solid var(--setup-rule);
    margin-block: 0.35rem;
  }
  .vault-list li + li {
    border-top: 1px solid var(--setup-rule);
  }
</style>
