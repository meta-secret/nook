<script lang="ts">
  import VaultRegistration from './VaultRegistration.svelte'
  import { Vault } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import type { PlannedDecision } from './identity-plan.svelte'
  type ProviderIdentityChoice = PlannedDecision['choice']
  type Details = ProviderIdentityChoice['details']
  type ProviderVaultSummary = ProviderIdentityChoice['vaults'][number]

  let {
    vault,
    stores,
    standing,
    countId,
  }: {
    vault: VaultState
    stores: {
      listed: ProviderVaultSummary[]
      linkedOnly: Details['vaults']
      links: ReadonlyMap<string, Details['vaults'][number]>
      registrations: Extract<
        Details['devices'],
        { state: 'Listed' }
      >['registrations']
    }
    standing: string
    countId: string
  } = $props()

  const mixedAccess = $derived(
    stores.listed.some(
      (row) => row.access.state !== stores.listed[0]?.access.state,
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

<ul
  class="vault-list"
  {...stores.listed.length + stores.linkedOnly.length > 5 ? { tabindex: 0 } : {}}
  aria-labelledby={countId}
  data-testid="provider-keyring-vaults"
>
  {#each stores.listed as row (row.storeId)}
    {@const status = access(row)}
    {@const link = stores.links.get(row.storeId)}
    <li
      data-testid="inventory-vault"
      data-store-id={row.storeId}
      data-access={row.access.state}
    >
      <Vault size={17} strokeWidth={1.65} aria-hidden="true" />
      <p class="vault-name">
        {@render vaultLabel(
          row.name.state === 'named' ? row.name.name : '',
          row.shortId,
          row.storeId,
        )}
        {#if link}
          <VaultRegistration
            {vault}
            site={link.site}
            registrations={stores.registrations}
            storeId={row.storeId}
          />
        {/if}
      </p>
      {#if status && status !== standing}<p class="vault-status">
          {status}
        </p>{/if}
    </li>
  {/each}
  {#each stores.linkedOnly as link (link.store_id)}
    <li data-testid="inventory-linked-vault" data-store-id={link.store_id}>
      <Vault size={17} strokeWidth={1.65} aria-hidden="true" />
      <p class="vault-name">
        {@render vaultLabel(
          link.name.state === 'named' ? link.name.name : '',
          link.store_id.replace(/^store_/, '').slice(0, 8),
          link.store_id,
        )}
        <VaultRegistration
          {vault}
          site={link.site}
          registrations={stores.registrations}
          storeId={link.store_id}
        />
      </p>
      <p class="vault-status">
        {vault.t(I18N_KEYS.CloudInventoryLinkedOnly)}
      </p>
    </li>
  {/each}
</ul>

<style>
  .vault-list {
    display: grid;
    gap: 0.25rem;
    overflow-wrap: anywhere;
  }
  .vault-list[tabindex] {
    /* Local covers hide each fixed edge shadow at the end of its scroll range. */
    --edge: rgb(0 0 0 / 24%);
    background:
      linear-gradient(var(--setup-action) 50%, transparent) top / 100% 1.5rem
        no-repeat local,
      linear-gradient(transparent, var(--setup-action) 50%) bottom / 100% 1.5rem
        no-repeat local,
      linear-gradient(var(--edge), transparent) top / 100% 0.75rem no-repeat
        scroll,
      linear-gradient(transparent, var(--edge)) bottom / 100% 0.75rem no-repeat
        scroll;
    max-block-size: 13rem;
    overflow-y: auto;
    scrollbar-color: var(--setup-dim) transparent;
    scrollbar-width: thin;
    padding-inline-end: 0.5rem;
  }
  .vault-list:focus-visible {
    outline: 2px solid var(--setup-quiet);
    outline-offset: 2px;
  }
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) fit-content(48%);
    align-items: center;
    gap: 0.125rem 0.6rem;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius);
    background: var(--background);
    font-size: 0.875rem;
    line-height: 1.4;
  }
  li :global(svg) {
    color: var(--setup-quiet);
  }
  .short-id {
    color: var(--setup-quiet);
    font: 0.8125rem var(--font-mono);
  }
  .vault-status {
    color: var(--setup-quiet);
    font-size: 0.8125rem;
    text-align: end;
  }
  @container (max-width: 24rem) {
    li {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .vault-status {
      grid-column: 2;
      text-align: start;
    }
  }
</style>
