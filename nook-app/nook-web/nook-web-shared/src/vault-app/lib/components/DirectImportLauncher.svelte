<script lang="ts">
  import { onMount, onDestroy } from 'svelte'
  import {
    OpenCompanionLauncherIntent,
    type DirectImportIntent,
  } from '$web-shared/extension/companion-launcher-message'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    extensionConnectionBrowser,
    InstalledExtensionRuntimeKind,
  } from '$lib/extension/connect'
  import { extensionSetupBrowser } from '$lib/app/extension-setup'
  import { configured_vault_application_supports_extension } from '$app-wasm'

  let {
    intent,
    vault,
    busy,
  }: { intent: DirectImportIntent; vault: VaultState; busy: boolean } = $props()
  const proton = $derived(
    intent === OpenCompanionLauncherIntent.ProtonPassImport,
  )
  const testId = $derived(proton ? 'proton-pass' : 'bitwarden-cloud')
  let error = $state('')
  let mounted = true
  onDestroy(() => {
    mounted = false
  })
  let isOpeningExtension = $state(false)
  const supportsExtension = configured_vault_application_supports_extension()
  let extensionAvailable = $state(false)
  let requestedDirectImport = $state(false)

  onMount(() => {
    if (!supportsExtension) return
    function refreshExtensionPresence(): void {
      extensionAvailable =
        extensionConnectionBrowser.readInstalledExtensionRuntimeId().kind ===
        InstalledExtensionRuntimeKind.Installed
    }
    refreshExtensionPresence()
    return extensionSetupBrowser.observeExtensionSetupChanges(
      refreshExtensionPresence,
    )
  })

  async function openExtensionImport() {
    if (busy || isOpeningExtension) return
    error = ''
    requestedDirectImport = true
    if (!extensionAvailable) return
    isOpeningExtension = true
    try {
      if (
        !(await extensionConnectionBrowser.openDirectImport(intent)) &&
        mounted
      )
        error = vault.t(I18N_KEYS.PasswordImportExtensionUnavailable)
    } catch {
      if (mounted) error = vault.t(I18N_KEYS.PasswordImportExtensionUnavailable)
    } finally {
      isOpeningExtension = false
    }
  }

  async function installExtension(): Promise<void> {
    if (isOpeningExtension) return
    isOpeningExtension = true
    try {
      await extensionSetupBrowser.openExtensionInstaller()
    } catch {
      if (mounted) error = vault.t(I18N_KEYS.PasswordImportInstallerUnavailable)
    } finally {
      isOpeningExtension = false
    }
  }
</script>

{#if supportsExtension}
  <Button
    variant="outline"
    disabled={busy || isOpeningExtension}
    data-testid={`${testId}-open`}
    onclick={() => void openExtensionImport()}
  >
    {vault.t(
      proton
        ? I18N_KEYS.ProtonPassImportOpenExtension
        : I18N_KEYS.BitwardenImportOpenExtension,
    )}
  </Button>
  {#if requestedDirectImport && !extensionAvailable}
    <div class="space-y-2" data-testid={`${testId}-extension-required`}>
      <p role="status" class="text-sm text-muted-foreground">
        {vault.t(
          proton
            ? I18N_KEYS.ProtonPassImportRequiresExtension
            : I18N_KEYS.BitwardenImportRequiresExtension,
        )}
      </p>
      <Button
        variant="outline"
        disabled={isOpeningExtension}
        data-testid={`${testId}-install`}
        onclick={() => void installExtension()}
      >
        {vault.t(I18N_KEYS.ExtensionSetupInstallCta)}
      </Button>
    </div>
  {/if}
{/if}

{#if error}
  <p class="text-sm text-destructive" role="alert">{error}</p>
{/if}
