<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { PlannedDecision } from './identity-plan.svelte'
  type ProviderIdentityChoice = PlannedDecision['choice']
  type ProviderVaultSummary = ProviderIdentityChoice['vaults'][number]

  let {
    vault,
    choice,
    standing,
  }: {
    vault: VaultState
    choice: ProviderIdentityChoice
    standing: string
  } = $props()

  const linkedOnly = $derived(
    choice.details.vaults.filter(
      (link) => !choice.vaults.some((row) => row.storeId === link.store_id),
    ),
  )
  const mixedAccess = $derived(
    choice.vaults.some(
      (row) => row.access.state !== choice.vaults[0]?.access.state,
    ),
  )

  function access(row: ProviderVaultSummary): string {
    switch (row.access.state) {
      case 'syncs':
        return mixedAccess ? vault.t(I18N_KEYS.CloudInventorySyncs) : ''
      case 'granted':
        return mixedAccess ? vault.t(I18N_KEYS.CloudInventoryGranted) : ''
      case 'requested':
        return vault.t(I18N_KEYS.AccessCheckIdentityRequested)
      case 'unchecked':
        return mixedAccess ? vault.t(I18N_KEYS.CloudInventoryUnchecked) : ''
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
        {@const status = access(row)}
        {@const name = row.name.state === 'named' ? row.name.name : row.shortId}
        <li
          class="min-w-0 break-words py-2"
          data-testid="inventory-vault"
          data-store-id={row.storeId}
          data-access={row.access.state}
        >
          <p class="font-medium">
            {name}
          </p>
          {#if status && status !== standing}<p
              class="text-sm text-muted-foreground"
            >
              {status}
            </p>{/if}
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
