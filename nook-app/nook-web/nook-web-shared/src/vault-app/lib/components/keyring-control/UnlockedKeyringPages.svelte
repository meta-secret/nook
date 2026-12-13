<!--
The pages of a keyring unlocked while none of its vaults is open, from its
overview on the hub: Sync, Devices, Add a device, Keys and Settings. They
act on the keyring's log with its app key, so no vault opens for them.
Back returns to the overview.
-->
<script lang="ts">
  import { untrack } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import AddDeviceFlow from '$lib/components/add-device/AddDeviceFlow.svelte'
  import AuthStorage from '$lib/components/AuthStorage.svelte'
  import { KeyringDirectoryLoader } from '$lib/components/keyrings/keyring-directory-loader.svelte'
  import BrowserSettingsPanel from '$lib/components/settings/BrowserSettingsPanel.svelte'
  import ManageSection from '$lib/components/settings/ManageSection.svelte'
  import {
    WorkspacePageScope,
    WorkspaceBack,
    WorkspaceNavigation,
  } from '$lib/components/workspace/manage-nav'
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringPages } from '$lib/vault/keyring-pages'
  import { LoginSetupKind } from '$lib/vault/state/provider.svelte'
  import { WorkspaceSection } from '$lib/vault/state/ui.svelte'
  import KeyringDevicesPanel from './KeyringDevicesPanel.svelte'
  import KeyringKeysPage from './KeyringKeysPage.svelte'
  import KeyringMountsPanel from './KeyringMountsPanel.svelte'
  import KeyringPageFrame from './KeyringPageFrame.svelte'

  let { vault }: { vault: VaultState } = $props()

  const pages = new KeyringPages(untrack(() => vault))
  const directory = new KeyringDirectoryLoader(untrack(() => vault))
  const section = $derived(vault.keyringPage)
  const keyringName = $derived(
    directory.currentLabel || vault.t(I18N_KEYS.WorkspaceIdentityFallback),
  )
  const adding = $derived(
    vault.addProviderOpen || vault.loginSetup.kind === LoginSetupKind.Active,
  )
  // Adding a provider opened from the overview returns there once it adds one.
  $effect(() => {
    void vault.addProviderOpen
    void vault.providers.length
    untrack(() => pages.followProviderAdd())
  })
  const title = $derived.by(() => {
    if (section === WorkspaceSection.Sync && adding)
      return vault.t(I18N_KEYS.SettingsAddSyncProvider)
    const page = new WorkspaceNavigation(section).page
    switch (page.scope) {
      case WorkspacePageScope.Main:
      case WorkspacePageScope.Invitation:
        return keyringName
      case WorkspacePageScope.Keyring:
      case WorkspacePageScope.Vault:
        return vault.t(page.titleKey)
    }
  })
</script>

{#if section === WorkspaceSection.AddDevice}
  <AddDeviceFlow
    {vault}
    {keyringName}
    backLabel={vault.t(new WorkspaceBack(vault.deviceInviteOrigin).labelKey)}
    onBack={() => pages.back()}
    onOpenSync={() => pages.addSyncProvider()}
    onManageAccounts={() => pages.show(WorkspaceSection.Sync)}
  />
{:else}
  <KeyringPageFrame
    keyringName={section === WorkspaceSection.Settings ? '' : keyringName}
    {title}
    testId={section}
    backLabel={vault.t(I18N_KEYS.CommonBack)}
    onBack={() => pages.back()}
  >
    {#if section === WorkspaceSection.Sync}
      <ManageSection
        compact
        title={vault.t(I18N_KEYS.WorkspaceSectionSync)}
        subtitle={adding
          ? ''
          : vault.t(I18N_KEYS.WorkspaceSectionSyncDescription)}
        testId="storage-providers-section"
      >
        <AuthStorage
          {vault}
          embedded
          hostBack
          syncProviders={vault.syncProviders}
          manualProviderSync={vault.manualProviderSync}
          isVerifying={vault.isVerifying}
          isInitializing={vault.isInitializing}
          addProviderOpen={vault.addProviderOpen}
          loginSetup={vault.loginSetup}
          onReconnect={() => pages.connectProvider()}
          onSyncProvider={() => pages.syncLog()}
          onBeginAddProvider={() => vault.beginAddProvider()}
          onCancelAddProvider={() => vault.cancelAddProvider()}
          onBeginSetup={(
            request: Parameters<typeof vault.beginProviderSetup>[0],
          ) => vault.beginProviderSetup(request)}
          onCancelSetup={() => vault.cancelProviderSetup()}
          onRemoveProvider={(id: string) => pages.removeProvider(id)}
        />
        <KeyringMountsPanel {vault} />
      </ManageSection>
    {:else if section === WorkspaceSection.Devices}
      <KeyringDevicesPanel {vault} />
    {:else if section === WorkspaceSection.Keys}
      <KeyringKeysPage {vault} />
    {:else}
      <BrowserSettingsPanel {vault} />
    {/if}
    <!-- The access gate draws the status line under the page. -->
    {#snippet footer()}{/snippet}
  </KeyringPageFrame>
{/if}
