<script lang="ts">
  import { Cloud, FolderKey, KeyRound, LayoutDashboard, MonitorSmartphone, Settings } from '@lucide/svelte'
  import { NookKeyringHealthStage, NookKeyringNextStep, type NookKeyringHealth } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'

  let {
    vault,
    health,
    onOpen,
  }: {
    vault: VaultState
    health: NookKeyringHealth
    onOpen: (section: WorkspaceSection) => void
  } = $props()

  const pages = [
    { section: WorkspaceSection.Overview, icon: LayoutDashboard, label: I18N_KEYS.WorkspaceSectionOverview },
    { section: WorkspaceSection.Vaults, icon: FolderKey, label: I18N_KEYS.WorkspaceNavShortVaults },
    { section: WorkspaceSection.Sync, icon: Cloud, label: I18N_KEYS.WorkspaceSectionSync },
    { section: WorkspaceSection.Devices, icon: MonitorSmartphone, label: I18N_KEYS.WorkspaceSectionDevices },
    { section: WorkspaceSection.Keys, icon: KeyRound, label: I18N_KEYS.WorkspaceNavShortKeys },
    { section: WorkspaceSection.Settings, icon: Settings, label: I18N_KEYS.WorkspaceNavShortSettings },
  ] as const
  const snapshot = $derived(vault.keyringControl.snapshot)
  // Devices presents keyring joins and vault access as separate approvals.
  const pending = $derived(vault.pendingJoins.length + (snapshot === false ? 0 : snapshot.joinRequests.length))
</script>

<nav
  aria-label={vault.t(I18N_KEYS.WorkspaceNavLabel)}
  class="nk-keyring-navigation"
  data-testid="keyring-navigation"
>
  {#each pages as page (page.section)}
    {@const current = page.section === vault.workspaceSection}
    {@const label = vault.t(page.label)}
    <Button
      variant="plain"
      class="flex min-h-11 min-w-11 items-center nk-keyring-destination font-medium text-muted-foreground hover:bg-muted focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring aria-[current=page]:bg-accent aria-[current=page]:text-accent-foreground"
      data-testid="keyring-nav-{page.section}"
      title={label}
      {...current ? { 'aria-current': 'page' } : {}}
      onclick={() => {
        if (!current) onOpen(page.section)
      }}
    >
      <span class="relative shrink-0">
        <page.icon class="size-5" aria-hidden="true" />
        {#if page.section === WorkspaceSection.Sync && health.stage === NookKeyringHealthStage.LocalOnly}
          <span class="absolute -end-1 -top-1 size-2 rounded-full bg-warning">
            <span class="sr-only">{vault.t(I18N_KEYS.WorkspaceNavSyncMissing)}</span>
          </span>
        {:else if page.section === WorkspaceSection.Devices}
          {#if pending}
            <span class="absolute -end-2 -top-2 min-w-4 rounded-full bg-primary px-1 text-center text-xs text-primary-foreground">
              <span class="sr-only">{vault.t(I18N_KEYS.IdentityControlJoinRequestsTitle)}</span>
              {pending}
            </span>
          {:else if health.nextStep === NookKeyringNextStep.AddDevice}
            <span class="absolute -end-1 -top-1 size-2 rounded-full bg-warning">
              <span class="sr-only">{vault.t(I18N_KEYS.IdentityProtectionActionAddDevice)}</span>
            </span>
          {/if}
        {/if}
      </span>
      <span class="nk-keyring-destination-label">{label}</span>
    </Button>
  {/each}
</nav>
