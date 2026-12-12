<script lang="ts">
  import type { ProviderKeyringDetails } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceEvidence from './DeviceEvidence.svelte'

  type Listed = Extract<ProviderKeyringDetails['devices'], { state: 'Listed' }>
  let {
    vault,
    site,
    registrations,
    storeId,
  }: {
    vault: VaultState
    site?: ProviderKeyringDetails['site']
    registrations: Listed['registrations']
    storeId: string
  } = $props()
  const registration = $derived(
    registrations.find((entry) => entry.store_id === storeId),
  )
  const origin = $derived(site || registration?.site)
  const format: Intl.DateTimeFormatOptions = {
    dateStyle: 'medium',
    timeStyle: 'short',
  }
</script>

{#if origin && origin.state !== 'Unrecorded'}
  <span class="block wrap-anywhere text-xs text-muted-foreground">
    {vault.t(I18N_KEYS.ProviderVaultsRegisteredFrom)}
    <bdi dir="ltr">{origin.origin}</bdi>
  </span>
  {#if origin.state === 'RecordedWithPasskey'}
    <span class="block wrap-anywhere text-xs text-muted-foreground">
      {vault.t(I18N_KEYS.ProviderVaultsPasskeyDomain)}
      <bdi dir="ltr">{origin.rp_id}</bdi>
    </span>
  {/if}
{/if}
{#if registration}
  {#if registration.registered_at.state === 'reported'}
    <span class="block text-xs text-muted-foreground">
      {vault.t(I18N_KEYS.ProviderVaultsRegisteredAt)}
      {new Intl.DateTimeFormat(vault.locale, format).format(
        registration.registered_at.at,
      )}
    </span>
  {/if}
  <span class="block wrap-anywhere text-xs text-muted-foreground">
    {vault.t(I18N_KEYS.ProviderVaultsRegisteredBy)}
    <DeviceEvidence
      {vault}
      member={registration.registrar.state === 'Member' &&
        registration.registrar.member}
      device={registration.registrar_device}
    />
  </span>
{/if}
