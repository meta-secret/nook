<script lang="ts">
  import { ChevronDown, Vault } from '@lucide/svelte'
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

  let expanded = $state(false)
  const listId = $props.id()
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

{#snippet countLabel()}
  <Vault size={16} strokeWidth={1.65} aria-hidden="true" />
  <span
    >{vault.t(I18N_KEYS.WorkspaceStatsVaults)}
    <span class="count">{count}</span></span
  >
{/snippet}

<div class="membership-strip">
  {@render children()}
  {#if count}
    <button
      type="button"
      class="vault-count"
      data-testid="inventory-vault-count"
      aria-expanded={expanded}
      aria-controls={listId}
      onclick={() => (expanded = !expanded)}
    >
      {@render countLabel()}
      <ChevronDown size={14} aria-hidden="true" />
    </button>
  {:else}
    <span class="vault-count" data-testid="inventory-vault-count"
      >{@render countLabel()}</span
    >
  {/if}
</div>
{#if count}
  <div hidden={!expanded} id={listId} data-testid="provider-keyring-vaults">
    <ul class="vault-list">
      {#each stores.listed as row (row.storeId)}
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
      {#each stores.linkedOnly as link (link.store_id)}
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
  </div>
{/if}

<style>
  .membership-strip,
  .vault-count {
    display: flex;
    align-items: center;
  }
  .membership-strip {
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
  }
  .vault-count {
    min-height: 44px;
    gap: 0.375rem;
    color: var(--setup-quiet);
    font-size: 0.875rem;
  }
  button.vault-count {
    padding-inline: 0.375rem;
    cursor: pointer;
  }
  button.vault-count:hover {
    color: var(--setup-ink);
  }
  button.vault-count:focus-visible {
    outline: 2px solid var(--setup-dim);
    outline-offset: -2px;
  }
  button[aria-expanded='true'] :global(svg:last-child) {
    transform: rotate(180deg);
  }
  .count {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
  @media (max-width: 360px) {
    .membership-strip {
      column-gap: 0.25rem;
    }
    .vault-count {
      gap: 0.25rem;
    }
    button.vault-count {
      padding-inline: 0.125rem;
    }
  }
  .vault-list {
    padding-inline-start: 0.625rem;
    border-inline-start: 1px solid var(--setup-rule);
  }
</style>
