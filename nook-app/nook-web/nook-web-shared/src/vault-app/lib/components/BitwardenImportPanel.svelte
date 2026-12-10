<script lang="ts">
  import { TriangleAlert, Upload } from '@lucide/svelte'
  import { extensionConnectionBrowser, InstalledExtensionRuntimeKind } from '$lib/extension/connect'
  import { extensionSetupBrowser } from '$lib/app/extension-setup'
  import { configured_vault_application_supports_extension } from '$app-wasm'
  import ImportFilePicker from './ImportFilePicker.svelte'
  import { ImportPasswordField } from './import-panel'
  import { onDestroy, onMount, tick } from 'svelte'
  import {
    SecretFailurePresentation,
    type SecretOperationResult,
  } from '$lib/vault/secret-operation-failure'
  type BitwardenVaultImport = {
    readonly json: string
    readonly password: string
  }

  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import BackButton from '$lib/components/workspace/BackButton.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import type { NookImportResult } from '$lib/nook'
  import { Button } from '$lib/components/ui/button'
  import PasswordImportReport from './PasswordImportReport.svelte'
  import ImportProgress from '$lib/components/ImportProgress.svelte'
  import {
    ImportFileSelectionKind,
    ImportOutcomeKind,
    type ImportFileSelection,
    type ImportOutcome,
  } from './bitwarden-import-state'

  let {
    vault,
    isSaving,
    onImport,
    onClose,
    embedded = false,
  }: {
    vault: VaultState
    isSaving: boolean
    onImport: (
      args: BitwardenVaultImport,
    ) => Promise<SecretOperationResult<NookImportResult>>
    onClose?: () => void
    embedded?: boolean
  } = $props()

  let selectedFile = $state<ImportFileSelection>({
    kind: ImportFileSelectionKind.NotSelected,
  })
  let result = $state<ImportOutcome>({ kind: ImportOutcomeKind.NotRun })
  let error = $state('')
  const passwordField = new ImportPasswordField()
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
      extensionAvailable = extensionConnectionBrowser.readInstalledExtensionRuntimeId().kind ===
        InstalledExtensionRuntimeKind.Installed
    }
    refreshExtensionPresence()
    return extensionSetupBrowser.observeExtensionSetupChanges(refreshExtensionPresence)
  })

  async function openExtensionImport() {
    if (busy || isOpeningExtension) return
    error = ''
    requestedDirectImport = true
    if (!extensionAvailable) return
    isOpeningExtension = true
    try {
      if (!(await extensionConnectionBrowser.openBitwardenImport()) && mounted)
        error = vault.t(I18N_KEYS.BitwardenImportExtensionUnavailable)
    } catch {
      if (mounted) error = vault.t(I18N_KEYS.BitwardenImportExtensionUnavailable)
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
      if (mounted) error = vault.t(I18N_KEYS.BitwardenImportInstallerUnavailable)
    } finally {
      isOpeningExtension = false
    }
  }

  let isImporting = $state(false)
  const busy = $derived(isImporting || isSaving)

  function selectFile(event: Event) {
    const input = event.currentTarget
    if (!(input instanceof HTMLInputElement)) return
    passwordField.clear()
    const file = input.files?.[0]
    selectedFile = file
      ? { kind: ImportFileSelectionKind.Selected, file }
      : { kind: ImportFileSelectionKind.NotSelected }
    result = { kind: ImportOutcomeKind.NotRun }
    error = ''
  }

  async function importFile() {
    if (selectedFile.kind === ImportFileSelectionKind.NotSelected || busy)
      return
    const file = selectedFile.file
    const epoch = vault.sessionEpoch
    error = ''
    result = { kind: ImportOutcomeKind.NotRun }
    isImporting = true
    try {
      let json: string
      try {
        json = await file.text()
      } catch {
        error = vault.t(I18N_KEYS.PasswordImportInvalidExport)
        return
      }
      if (!mounted || vault.sessionEpoch !== epoch) return
      const onImportArgs: Parameters<typeof onImport>[0] = { json, password: passwordField.take() }
      json = ''
      const imported = await onImport(onImportArgs)
      if (!mounted || vault.sessionEpoch !== epoch) {
        if (imported.isOk()) imported.value.free()
        return
      }
      if (imported.isErr()) {
        error = new SecretFailurePresentation(vault).message(imported.error)
        return
      }
      result = {
        kind: ImportOutcomeKind.Completed,
        result: imported.value,
      }
    } finally {
      passwordField.clear()
      isImporting = false
      if (error && mounted) {
        await tick()
        passwordField.focus()
      }
    }
  }
</script>

<div class="space-y-4" data-testid="bitwarden-import-panel">
  {#if onClose}
    <BackButton
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="bitwarden-import-back"
      onBack={onClose}
    />
  {/if}

  {#if !embedded}
    <div>
      <h2 class="text-lg font-semibold text-foreground">
        {vault.t(I18N_KEYS.BitwardenImportTitle)}
      </h2>
      <p class="mt-1 text-sm text-muted-foreground">
        {vault.t(I18N_KEYS.BitwardenImportDescription)}
      </p>
    </div>
  {/if}

  {#if supportsExtension}
    <Button variant="outline" disabled={busy || isOpeningExtension} data-testid="bitwarden-cloud-open" onclick={() => void openExtensionImport()}>
      {vault.t(I18N_KEYS.BitwardenImportOpenExtension)}
    </Button>
    {#if requestedDirectImport && !extensionAvailable}
      <div class="space-y-2" data-testid="bitwarden-cloud-extension-required">
        <p role="status" class="text-sm text-muted-foreground">{vault.t(I18N_KEYS.BitwardenImportRequiresExtension)}</p>
        <Button variant="outline" disabled={isOpeningExtension} data-testid="bitwarden-cloud-install" onclick={() => void installExtension()}>
          {vault.t(I18N_KEYS.ExtensionSetupInstallCta)}
        </Button>
      </div>
    {/if}
  {/if}

  <div class="space-y-3">
      <ImportFilePicker
        label={vault.t(I18N_KEYS.BitwardenImportFileLabel)}
        action={vault.t(selectedFile.kind === ImportFileSelectionKind.Selected ? I18N_KEYS.PasswordImportChangeFile : I18N_KEYS.PasswordImportChooseFile)}
        filename={selectedFile.kind === ImportFileSelectionKind.Selected ? selectedFile.file.name : ''}
        accept="application/json,.json"
        disabled={busy}
        testId="bitwarden-json-file"
        onchange={selectFile}
      />
      <label class="block space-y-2 text-sm font-medium text-foreground">
        <span>{vault.t(I18N_KEYS.BitwardenImportPasswordLabel)}</span>
        <input
          type="password"
          autocomplete="off"
          data-testid="bitwarden-export-password"
          disabled={busy}
          {@attach passwordField.attach}
          placeholder={vault.t(I18N_KEYS.BitwardenImportPasswordPlaceholder)}
          class="block w-full rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground placeholder:text-muted-foreground"
        />
        <span class="block text-xs font-normal text-muted-foreground">
          {vault.t(I18N_KEYS.BitwardenImportPasswordHint)}
        </span>
      </label>

      <div class="@container">
        <div class="grid gap-3 @min-[32rem]:grid-cols-[1.2fr_1fr]">
          <section class="border border-border bg-background/40 p-4">
            <h3 class="mb-2 text-sm font-semibold">{vault.t(I18N_KEYS.BitwardenImportExportHintTitle)}</h3>
            <ol class="grid gap-1.5">
              {#each vault.t(I18N_KEYS.BitwardenImportExportHint).split(' → ') as step, index (step)}
                <li class="flex gap-2 text-xs leading-relaxed"><span class="grid size-5 shrink-0 place-items-center border border-border font-mono">{index + 1}</span>{step}</li>
              {/each}
            </ol>
          </section>
          <aside class="flex items-start gap-2 border border-muted-foreground/50 bg-background/60 p-4">
            <TriangleAlert class="size-5 shrink-0" />
            <div><h3 class="text-sm font-semibold">{vault.t(I18N_KEYS.PasswordImportSafety)}</h3><p class="mt-1 text-xs leading-relaxed text-muted-foreground">{vault.t(I18N_KEYS.PasswordImportCleanup)}</p></div>
          </aside>
        </div>
      </div>

      <div class="mt-6 flex flex-wrap items-center gap-3 border-t border-border pt-4">
      <Button class="order-last ml-auto"
        data-testid="bitwarden-import-submit"
        disabled={selectedFile.kind === ImportFileSelectionKind.NotSelected || busy}
        onclick={() => void importFile()}
      >
        <Upload class="size-4" />
        {busy
          ? vault.t(I18N_KEYS.BitwardenImportImporting)
          : vault.t(I18N_KEYS.BitwardenImportImport)}
      </Button>
      {#if selectedFile.kind === ImportFileSelectionKind.NotSelected}
        <span class="text-xs text-muted-foreground">{vault.t(I18N_KEYS.PasswordImportFileHint)}</span>
      {/if}
      </div>

      {#if isImporting}
        <ImportProgress {vault} testId="bitwarden-import-progress" />
      {/if}

      {#if error}
        <p
          class="text-sm text-destructive"
          role="alert"
          data-testid="bitwarden-import-error"
        >
          {error}
        </p>
      {/if}

      <PasswordImportReport
        {vault}
        importedKey={I18N_KEYS.BitwardenImportResultImported}
        skippedKey={I18N_KEYS.BitwardenImportResultSkipped}
        testId="bitwarden-import-result"
        result={result.kind === ImportOutcomeKind.Completed ? result.result : false}
      />
  </div>
</div>
