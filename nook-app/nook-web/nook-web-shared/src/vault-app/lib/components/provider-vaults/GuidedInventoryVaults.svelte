<script lang="ts">
  import { Vault } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { PlannedDecision } from './identity-plan.svelte'
  type ProviderIdentityChoice = PlannedDecision['choice']
  type ProviderVaultSummary = ProviderIdentityChoice['vaults'][number]

  let {
    vault,
    choice,
    standing,
    children,
  }: {
    vault: VaultState
    choice: ProviderIdentityChoice
    standing: string
    children: Snippet
  } = $props()

  const countId = $props.id()
  const stores = $derived.by(() => {
    const listed = new Map(choice.vaults.map((row) => [row.storeId, row]))
    const links = new Map(
      choice.details.vaults.map((link) => [link.store_id, link]),
    )
    const linkedOnly = [...links.values()].filter(
      (link) => !listed.has(link.store_id),
    )
    return { listed: [...listed.values()], linkedOnly }
  })
  const count = $derived(stores.listed.length + stores.linkedOnly.length)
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

{#snippet vaultLabel(label: string, shortId: string, storeId: string)}
  {#if label.trim()}
    {label}
  {:else}
    {vault.t(I18N_KEYS.WorkspaceVaultFallback)}
    <span class="short-id" title={storeId}>{shortId}</span>
  {/if}
{/snippet}

{#snippet vaultList()}
  <ul
    class="vault-list"
    aria-labelledby={countId}
    data-testid="provider-keyring-vaults"
  >
    {#each stores.listed as row (row.storeId)}
      {@const status = access(row)}
      <li
        data-testid="inventory-vault"
        data-store-id={row.storeId}
        data-access={row.access.state}
      >
        <Vault size={17} strokeWidth={1.65} aria-hidden="true" />
        <div>
          <p class="vault-name">
            {@render vaultLabel(
              row.name.state === 'named' ? row.name.name : '',
              row.shortId,
              row.storeId,
            )}
          </p>
          {#if status && status !== standing}<p class="vault-status">
              {status}
            </p>{/if}
        </div>
      </li>
    {/each}
    {#each stores.linkedOnly as link (link.store_id)}
      <li data-testid="inventory-linked-vault" data-store-id={link.store_id}>
        <Vault size={17} strokeWidth={1.65} aria-hidden="true" />
        <div>
          <p class="vault-name">
            {@render vaultLabel(
              link.name.state === 'named' ? link.name.name : '',
              link.store_id.replace(/^store_/, '').slice(0, 8),
              link.store_id,
            )}
          </p>
          <p class="vault-status">
            {vault.t(I18N_KEYS.CloudInventoryLinkedOnly)}
          </p>
        </div>
      </li>
    {/each}
  </ul>
{/snippet}

<div class="keyring-contents" class:single={count === 1}>
  <span
    id={countId}
    class="vault-count"
    class:sr-only={count === 1}
    data-testid="inventory-vault-count"
  >
    {vault.t(I18N_KEYS.WorkspaceStatsVaults)} <span class="count">{count}</span>
  </span>
  {#if count === 1}{@render vaultList()}{/if}
  <div class="membership-actions">{@render children()}</div>
  {#if count > 1}{@render vaultList()}{/if}
</div>

<style>
  .keyring-contents {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.5rem 0.75rem;
    padding-block-start: 0.5rem;
  }
  .membership-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.35rem;
  }
  .keyring-contents:not(.single) .vault-list {
    grid-column: 1 / -1;
  }
  @media (max-width: 440px) {
    .keyring-contents.single {
      grid-template-columns: minmax(0, 1fr);
    }
    .single .membership-actions {
      justify-content: start;
    }
  }
  .vault-count,
  .vault-status {
    color: var(--setup-quiet);
    font-size: 0.875rem;
  }
  .count,
  .short-id {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
  .vault-list {
    display: grid;
    gap: 0.625rem;
    padding-block-end: 0.25rem;
  }
  .vault-list li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: start;
    gap: 0.5rem;
    overflow-wrap: anywhere;
  }
  .vault-list li :global(svg) {
    color: var(--setup-dim);
    margin-top: 0.15rem;
  }
  .vault-name {
    font-weight: 550;
    color: var(--setup-ink);
  }
</style>
