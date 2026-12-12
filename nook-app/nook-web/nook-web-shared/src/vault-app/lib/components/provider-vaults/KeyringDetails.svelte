<script lang="ts">
  import DeviceEvidence from './DeviceEvidence.svelte'
  import VaultRegistration from './VaultRegistration.svelte'
  import { ChevronRight } from '@lucide/svelte'
  import type { ProviderKeyringDetails } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    devices,
    vaults,
  }: {
    vault: VaultState
    devices: ProviderKeyringDetails['devices']
    vaults?: ProviderKeyringDetails['vaults']
  } = $props()

  const vaultsLabel: Parameters<typeof vault.t>[0] = $derived({
    key: I18N_KEYS.ProviderVaultsVaultsDisclosure,
    replacements: { count: String(vaults?.length || 0) },
  })

  const devicesLabel = $derived.by(() => {
    switch (devices.state) {
      case 'Locked':
      case 'Unavailable':
        return vault.t(I18N_KEYS.WorkspaceSectionDevices)
      case 'Listed': {
        const label: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.ProviderVaultsDevicesDisclosure,
          replacements: { count: String(devices.devices.length) },
        }
        return vault.t(label)
      }
    }
  })
</script>

{#snippet summary(label: string)}
  <summary
    class="flex w-full cursor-pointer list-none items-center justify-between gap-3 px-1 py-2.5 text-sm font-medium text-foreground hover:text-primary focus-visible:-outline-offset-2 focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"
  >
    {label}
    <ChevronRight
      class="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-90"
      aria-hidden="true"
    />
  </summary>
{/snippet}

<div class="divide-y divide-border/70 border-y border-border/70">
  {#if vaults}
    <details class="group min-w-0" data-testid="provider-keyring-vaults">
      {@render summary(vault.t(vaultsLabel))}
      {#if vaults.length === 0}
        <p class="px-1 pb-2.5 text-xs text-muted-foreground">
          {vault.t(I18N_KEYS.ProviderVaultsNoLinkedVaults)}
        </p>
      {:else}
        <ul class="divide-y divide-border/60 px-1 pb-1">
          {#each vaults as entry (entry.store_id)}
            <li class="min-w-0 space-y-1 py-1.5 text-sm">
              {#if entry.name.state === 'named'}
                <p class="break-words">{entry.name.name}</p>
              {:else}
                <p class="text-muted-foreground">
                  {vault.t(I18N_KEYS.ProviderVaultsVaultNameUnavailable)}
                </p>
              {/if}
              <VaultRegistration
                {vault}
                site={entry.site}
                storeId={entry.store_id}
                registrations={devices.state === 'Listed'
                  ? devices.registrations
                  : []}
              />
              <p class="break-all font-mono text-xs text-muted-foreground">
                {entry.store_id}
              </p>
            </li>
          {/each}
        </ul>
      {/if}
    </details>
  {/if}
  <details class="group min-w-0" data-testid="provider-keyring-devices">
    {@render summary(devicesLabel)}
    {#if devices.state === 'Locked'}
      <p class="px-1 pb-2.5 text-xs text-muted-foreground">
        {vault.t(I18N_KEYS.ProviderVaultsDevicesLocked)}
      </p>
    {:else if devices.state === 'Unavailable'}
      <p class="px-1 pb-2.5 text-xs text-muted-foreground">
        {vault.t(I18N_KEYS.ProviderVaultsDevicesUnavailable)}
      </p>
    {:else}
      <p class="wrap-anywhere px-1 pb-1.5 text-xs text-muted-foreground">
        {vault.t(I18N_KEYS.ProviderVaultsCreatedBy)}
        <DeviceEvidence
          {vault}
          member={devices.creator}
          device={devices.creator_device}
        />
      </p>
      <ul class="divide-y divide-border/60 px-1 pb-1">
        {#each devices.devices as device (device.app_id)}
          <li
            class="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5 py-1.5 text-sm"
          >
            {#if device.label}
              <span class="max-w-full min-w-0 break-words">{device.label}</span>
            {/if}
            <span
              class="min-w-0 break-all font-mono text-xs text-muted-foreground"
            >
              {device.app_id}
            </span>
          </li>
        {:else}
          <li class="pb-2.5 text-xs text-muted-foreground">
            {vault.t(I18N_KEYS.ProviderVaultsNoLinkedDevices)}
          </li>
        {/each}
      </ul>
    {/if}
  </details>
</div>
