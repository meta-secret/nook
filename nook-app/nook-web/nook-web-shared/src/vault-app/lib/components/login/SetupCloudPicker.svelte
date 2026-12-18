<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Check } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import {
    localizeProviderLabel,
    localizedProviderStorageDetail,
    type StorageProvider,
  } from '$lib/auth/providers'
  import SetupCloudMark from './SetupCloudMark.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    SETUP_CLOUD_SERVICES,
    SetupCloudBrand,
    SetupCloudService,
    type SetupCloudOption,
  } from './setup-cloud-service'
  import { getContext, hasContext, onMount, tick } from 'svelte'

  import { GuidedDriveConsent } from './guided-drive-consent.svelte'

  const drive = hasContext(GuidedDriveConsent)
    ? getContext<GuidedDriveConsent>(GuidedDriveConsent)
    : false
  let {
    vault,
    mounts,
    selectedId,
    focusCurrent,
    onConnect,
    onKeep,
  }: {
    vault: VaultState
    mounts: StorageProvider[]
    selectedId: string
    focusCurrent: boolean
    onConnect: (service: SetupCloudOption) => void
    onKeep: (mount: StorageProvider) => void
  } = $props()

  function details(mount: StorageProvider): string {
    const title: Parameters<typeof localizeProviderLabel>[0] = {
      label: mount.label,
      t: vault.t,
    }
    const detail: Parameters<typeof localizedProviderStorageDetail>[0] = {
      provider: mount,
      t: vault.t,
    }
    return [
      localizeProviderLabel(title),
      localizedProviderStorageDetail(detail),
    ]
      .filter(Boolean)
      .join(' · ')
  }

  const services = $derived.by(() =>
    SETUP_CLOUD_SERVICES.flatMap((service) => {
      const provider = new SetupCloudService(service.kind)
      if (!provider.supports(vault.vaultArchitecture.replication_type))
        return []
      return [
        {
          ...service,
          mounts: mounts.filter((mount) => provider.matches(mount)),
        },
      ]
    }),
  )
  let expanded = $state<SetupCloudBrand | false>(false)
  const expandedService = $derived(
    services.find(
      (service) => service.brand === expanded && service.mounts.length > 1,
    ),
  )

  function isCurrent(mount: StorageProvider): boolean {
    return mount.id === selectedId && mount.syncCheckpoint.state === 'synced'
  }

  type CloudActionLabel = {
    cloud: string
    current: boolean
  }

  function useLabel({ cloud, current }: CloudActionLabel): string {
    const action: Parameters<typeof vault.t>[0] = {
      key: current
        ? I18N_KEYS.FirstRunGuideKeepCloud
        : I18N_KEYS.FirstRunGuideChooseOtherCloud,
      replacements: { cloud },
    }
    return vault.t(action)
  }

  async function choose(service: (typeof services)[number]): Promise<void> {
    if (service.mounts.length > 1) {
      expanded = expanded === service.brand ? false : service.brand
      if (expanded) {
        await tick()
        const account =
          field.querySelector<HTMLButtonElement>('.accounts [aria-current]') ||
          field.querySelector<HTMLButtonElement>('.accounts button')
        account?.focus()
      }
    } else if (service.mounts[0]) {
      onKeep(service.mounts[0])
    } else {
      onConnect(service)
    }
  }

  function closeAccounts(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !expandedService) return
    event.preventDefault()
    document.getElementById(expandedService.testId)?.focus()
    expanded = false
  }

  function dismissOutside(target: Event['target']): void {
    if (expanded && target instanceof Node && !field.contains(target))
      expanded = false
  }

  let field: HTMLFieldSetElement
  onMount(() => {
    if (
      drive &&
      services.some(
        (s) => s.brand === SetupCloudBrand.Drive && !s.mounts.length,
      )
    )
      void drive.prepare()
  })

  // Post-login sync can keep this fieldset disabled after the workspace
  // appears. Focus it once when enabled, unless the user has moved on.
  let focusPending = $state(true)
  $effect(() => {
    if (!focusPending || !focusCurrent || vault.isVerifying) return
    focusPending = false
    if (document.activeElement !== document.body) return
    const current = field.querySelector<HTMLButtonElement>(
      'button[aria-current="true"]',
    )
    const first = field.querySelector<HTMLButtonElement>('button')
    const target = current || first
    target?.focus()
  })
</script>

<svelte:window
  onpointerdown={(event: PointerEvent) => dismissOutside(event.target)}
/>
<fieldset
  bind:this={field}
  disabled={vault.isVerifying}
  class="min-w-0"
  data-testid="provider-picker-list"
  onfocusout={(event) => dismissOutside(event.relatedTarget)}
>
  <legend class="sr-only">{vault.t(I18N_KEYS.FirstRunGuideChooseCloud)}</legend>
  <div class="services">
    {#each services as service (service.brand)}
      {@const current = service.mounts.some(isCurrent)}
      {@const multiple = service.mounts.length > 1}
      {@const preparing =
        service.brand === SetupCloudBrand.Drive &&
        !service.mounts.length &&
        drive &&
        drive.preparing}
      {@const awaitingConsent =
        service.brand === SetupCloudBrand.Drive &&
        !service.mounts.length &&
        vault.googleOAuthBusy}
      {@const busy = Boolean(preparing || awaitingConsent)}
      {@const label = vault.t(service.label)}
      {@const action: CloudActionLabel = { cloud: label, current }}
      <Button
        class="service"
        variant="plain"
        id={service.testId}
        data-testid={service.testId}
        aria-label={service.mounts.length === 1 ? useLabel(action) : label}
        {...current ? { 'aria-current': 'true' } : {}}
        {...multiple ? { 'aria-expanded': expanded === service.brand } : {}}
        aria-busy={busy}
        aria-disabled={busy}
        onkeydown={closeAccounts}
        onclick={() => !busy && choose(service)}
      >
        <span class="mark">
          <SetupCloudMark brand={service.brand} />
          {#if current}
            <span class="checked"><Check size={12} aria-hidden="true" /></span>
          {/if}
        </span>
        <span
          >{service.brand === SetupCloudBrand.S3
            ? vault.t(I18N_KEYS.FirstRunGuideS3Brand)
            : label}{#if busy}<span class="block text-xs"
              >{vault.t(
                preparing
                  ? I18N_KEYS.CommonLoading
                  : I18N_KEYS.ProviderSetupGoogleSigningIn,
              )}</span
            >{/if}</span
        >
      </Button>
    {/each}
  </div>
  {#if expandedService}
    <fieldset class="accounts">
      <legend class="sr-only">{vault.t(expandedService.label)}</legend>
      {#each expandedService.mounts as mount (mount.id)}
        {@const current = isCurrent(mount)}
        {@const action: CloudActionLabel = { cloud: details(mount), current }}
        <Button
          variant="plain"
          {...current ? { 'aria-current': 'true' } : {}}
          onkeydown={closeAccounts}
          onclick={() => onKeep(mount)}
        >
          {#if current}<Check size={14} aria-hidden="true" />{/if}
          {useLabel(action)}
        </Button>
      {/each}
    </fieldset>
  {/if}
</fieldset>

<style>
  .services {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr));
    gap: 0.75rem;
  }
  .services > :global(.service) {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.625rem;
    min-width: 0;
    min-height: 6rem;
    padding: 0.875rem 0.5rem;
    border-radius: var(--button-radius-compact);
    background: var(--card);
    text-align: center;
    font-size: 0.9375rem;
    font-weight: 550;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .services > :global(.service[aria-busy='true']) {
    cursor: progress;
  }
  .accounts {
    display: grid;
    min-width: 0;
    margin-top: 0.75rem;
    gap: 0.5rem;
  }
  .accounts :global(button) {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 3rem;
    padding: 0.75rem;
    border-radius: var(--button-radius-compact);
    background: var(--card);
    text-align: start;
    overflow-wrap: anywhere;
    font-size: 0.9375rem;
    color: var(--setup-ink);
  }
  .mark {
    display: grid;
    place-items: center;
    position: relative;
    width: 2rem;
    height: 2rem;
    color: var(--foreground);
  }
  /* Hover only outlines a tile: a tint would read as a selection. */
  .accounts :global(button:enabled:hover),
  .services > :global(.service:enabled:not([aria-disabled='true']):hover) {
    box-shadow: inset 0 0 0 1px var(--setup-dim);
  }
  .services > :global(.service[aria-current]),
  .services > :global(.service[aria-expanded='true']) {
    background: var(--setup-action);
  }
  .accounts :global(button:focus-visible),
  .services > :global(.service:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .checked {
    position: absolute;
    right: -0.3rem;
    bottom: -0.24rem;
    display: grid;
    place-items: center;
    width: 1.1rem;
    height: 1.1rem;
    border-radius: 50%;
    background: var(--foreground);
    color: var(--background);
  }
</style>
