<!-- Reuse provider setup and device management without the desktop card frame. -->
<script lang="ts">
  import type { Snippet } from 'svelte'
  import { ChevronDown, Cloud, MonitorSmartphone, Smartphone } from '@lucide/svelte'
  import { NookKeyringHealthStage, type NookKeyringHealth } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import { Button } from '$lib/components/ui/button'
  import FirstRunDiagram from '../login/FirstRunDiagram.svelte'
  import KeyringDevicesPanel from '../keyring-control/KeyringDevicesPanel.svelte'
  import { MobilePage, type MobilePlace } from './mobile-shell.svelte'
  import { mobileSyncCopy, mobileSyncJourney, type MobileSyncJourneyRequest } from './mobile-sync-journey'

  let { vault, place, health, keyringName, onAddDevice, providers }: {
    vault: VaultState
    place: MobilePlace
    health: NookKeyringHealth
    keyringName: string
    onAddDevice: () => void
    providers: Snippet
  } = $props()

  const copy = $derived(mobileSyncCopy(health.stage))
  const journey = $derived.by(() => {
    const request: MobileSyncJourneyRequest = { vault, stage: health.stage, keyringName }
    return mobileSyncJourney(request)
  })
  const scope = $derived.by(() => {
    const label: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceMobileSyncScope,
      replacements: { name: keyringName },
    }
    return vault.t(label)
  })
  const local = $derived(health.stage === NookKeyringHealthStage.LocalOnly)
  const adding = $derived(place.page === MobilePage.AddProvider)
  let devicesOpen = $derived(vault.workspaceSection === WorkspaceSection.Devices)
</script>

<div class="grid min-w-0 grid-cols-1 gap-5 px-4 pt-4 pb-6" data-testid="mobile-sync">
  {#if !adding}
    <header class="grid gap-2">
      <p class="nk-label">{vault.t(I18N_KEYS.WorkspaceSectionSync)}</p>
      <h1 class="text-2xl leading-tight font-semibold tracking-tight text-pretty">{vault.t(copy.title)}</h1>
      <p class="text-sm text-pretty text-muted-foreground">{vault.t(copy.body)}</p>
    </header>
    <div class="border border-border bg-card py-6">
      <FirstRunDiagram diagram={journey} />
    </div>
    {#if local && !vault.syncProviders.length}
      <Button class="min-h-12 w-full gap-2 whitespace-normal" data-testid="add-provider-btn" onclick={() => vault.beginAddProvider()}>
        <Cloud class="size-5 shrink-0" aria-hidden="true" />
        {vault.t(I18N_KEYS.IdentityProtectionActionAddSync)}
      </Button>
    {/if}
    <Button variant={local ? 'outline' : 'default'} class="min-h-12 w-full gap-2 whitespace-normal" data-testid="mobile-add-device" onclick={onAddDevice}>
      <Smartphone class="size-5 shrink-0" aria-hidden="true" />
      {vault.t(I18N_KEYS.IdentityHealthDeviceCta)}
    </Button>
  {/if}
  {#if adding || !local || vault.syncProviders.length}
    <p class="text-sm text-pretty text-muted-foreground wrap-anywhere" data-testid="mobile-sync-scope">
      {scope}
    </p>
    {@render providers()}
  {/if}
  {#if !adding}
    <details bind:open={devicesOpen} class="group min-w-0 border-t border-border" data-testid="mobile-devices">
      <summary class="flex min-h-12 cursor-pointer items-center gap-3 font-medium">
        <MonitorSmartphone class="size-5" aria-hidden="true" />
        {vault.t(I18N_KEYS.WorkspaceSectionDevices)}
        <ChevronDown class="ms-auto size-4 group-open:rotate-180" aria-hidden="true" />
      </summary>
      {#if devicesOpen}<KeyringDevicesPanel {vault} />{/if}
    </details>
  {/if}
</div>
