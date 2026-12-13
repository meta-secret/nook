<script lang="ts">
  import type { ProviderKeyringDetails } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    site,
    createdAt,
  }: {
    vault: VaultState
    site: ProviderKeyringDetails['site']
    createdAt: ProviderKeyringDetails['created_at']
  } = $props()
  const format: Intl.DateTimeFormatOptions = {
    dateStyle: 'medium',
    timeStyle: 'short',
  }
</script>

<div
  class="min-w-0 wrap-anywhere text-xs leading-relaxed text-muted-foreground"
  data-testid="keyring-origin"
>
  {#if site.state === 'Unrecorded'}
    <p>{vault.t(I18N_KEYS.ProviderVaultsSiteUnknown)}</p>
  {:else}
    <p>
      {vault.t(I18N_KEYS.ProviderVaultsCreatedFrom)}
      <bdi dir="ltr" class="font-medium text-foreground">{site.origin}</bdi>
    </p>
    {#if site.state === 'RecordedWithPasskey'}
      <p>
        {vault.t(I18N_KEYS.ProviderVaultsPasskeyDomain)}
        <bdi dir="ltr" class="font-medium text-foreground">{site.rp_id}</bdi>
      </p>
    {/if}
  {/if}
  {#if createdAt.state === 'reported'}
    <p>
      {vault.t(I18N_KEYS.ProviderVaultsCreatedAt)}
      {new Intl.DateTimeFormat(vault.locale, format).format(createdAt.at)}
    </p>
  {/if}
</div>
