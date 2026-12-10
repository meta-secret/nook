<script lang="ts">
  import { TriangleAlert, Upload } from '@lucide/svelte'
  import DirectImportLauncher from './DirectImportLauncher.svelte'
  import { OpenCompanionLauncherIntent } from '$web-shared/extension/companion-launcher-message'
  import { PASSWORD_IMPORT_PRESETS } from './password-manager-import-presets'
  import ImportFilePicker from './ImportFilePicker.svelte'
  import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
  import { SecretFailurePresentation } from '$lib/vault/secret-operation-failure'
  import { onDestroy, tick } from 'svelte'
  import { I18N_KEYS, type I18nKey, type PasswordImportMessageKeys } from '../../../generated/i18n-keys'
  import type { PasswordFileImportInput } from '$lib/vault/secret-imports.svelte'
  import { Button } from '$lib/components/ui/button'
  import PasswordImportReport from './PasswordImportReport.svelte'
  import ImportProgress from '$lib/components/ImportProgress.svelte'
  import {
    BinaryVaultFileImport,
    ImportPasswordField,
    TextVaultFileImport,
    ImportAttemptKind,
    type ImportPanelProps,
  } from '$lib/components/import-panel'
  import {
    ImportFileSelectionKind,
    PasswordImportFormat,
    PasswordImportOutcomeKind,
    type ImportFileSelection,
    type PasswordImportOutcome,
  } from './password-manager-import-state'

  type CommonProps = {
    messages: PasswordImportMessageKeys
    providerId: string
    fileTestId: string
    accept: string
  }
  type Props = CommonProps &
    (
      | (ImportPanelProps<string> & { format: PasswordImportFormat.Text })
      | (ImportPanelProps<Uint8Array> & {
          format: PasswordImportFormat.Binary
        })
      | (ImportPanelProps<PasswordFileImportInput> & {
          format: PasswordImportFormat.PasswordCapable
          passwordHint: I18nKey
          checkSize: (file: File) => void | Promise<void>
        })
    )

  let {
    messages,
    providerId,
    fileTestId,
    accept,
    ...workflow
  }: Props = $props()
  const panelTestId = $derived(`${providerId}-import-panel`)
  let selectedFile = $state<ImportFileSelection>({
    kind: ImportFileSelectionKind.NotSelected,
  })
  let result = $state<PasswordImportOutcome>({
    kind: PasswordImportOutcomeKind.NotRun,
  })
  let error = $state('')
  let isImporting = $state(false)
  const passwordField = new ImportPasswordField()
  let mounted = true
  onDestroy(() => {
    mounted = false
  })
  const busy = $derived(isImporting || workflow.isSaving)

  function selectFile(event: Event) {
    const input = event.currentTarget
    if (!(input instanceof HTMLInputElement)) return
    passwordField.clear()
    const file = input.files?.[0]
    selectedFile = file
      ? { kind: ImportFileSelectionKind.Selected, file }
      : { kind: ImportFileSelectionKind.NotSelected }
    result = { kind: PasswordImportOutcomeKind.NotRun }
    error = ''
  }

  async function readFile(file: File) {
    const provider = providerId
    const epoch = workflow.vault.sessionEpoch
    const current = () => mounted && providerId === provider && workflow.vault.sessionEpoch === epoch
    if (workflow.format === PasswordImportFormat.Text) {
      const request: ConstructorParameters<typeof TextVaultFileImport>[0] = {
        file,
        current,
        isSaving: workflow.isSaving,
        onImport: workflow.onImport,
      }
      return new TextVaultFileImport(request).execute()
    }
    const source = workflow
    if (source.format === PasswordImportFormat.PasswordCapable) {
      try {
        await source.checkSize(file)
      } catch (cause) {
        return { kind: ImportAttemptKind.Failed, error: new NativeVaultStorageFailure(cause) } as const
      }
      if (!current()) return { kind: ImportAttemptKind.Skipped } as const
    }
    const request: ConstructorParameters<typeof BinaryVaultFileImport>[0] = {
      file,
      current,
      isSaving: source.isSaving,
      onImport: (exportBytes) => {
        if (source.format === PasswordImportFormat.Binary)
          return source.onImport(exportBytes)
        const input: PasswordFileImportInput = { exportBytes, password: passwordField.take() }
        return source.onImport(input)
      },
    }
    return new BinaryVaultFileImport(request).execute()
  }

  async function importFile() {
    if (selectedFile.kind === ImportFileSelectionKind.NotSelected || busy)
      return
    result = { kind: PasswordImportOutcomeKind.NotRun }
    error = ''
    isImporting = true
    const epoch = workflow.vault.sessionEpoch
    try {
      const imported = await readFile(selectedFile.file)
      if (!mounted || workflow.vault.sessionEpoch !== epoch) {
        if (imported.kind === ImportAttemptKind.Completed) imported.result.free()
        return
      }
      if (imported.kind === ImportAttemptKind.Completed) {
        result = {
          kind: PasswordImportOutcomeKind.Completed,
          result: imported.result,
        }
      } else if (imported.kind === ImportAttemptKind.Failed) {
        error = new SecretFailurePresentation(workflow.vault).message(
          imported.error,
        )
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

<div class="space-y-4" data-testid={panelTestId}>
  {#if !workflow.embedded}
    <div>
      <h2 class="text-lg font-semibold text-foreground">
        {workflow.vault.t(messages.title)}
      </h2>
      <p class="mt-1 text-sm text-muted-foreground">
        {workflow.vault.t(messages.description)}
      </p>
    </div>
  {/if}

  {#if providerId === PASSWORD_IMPORT_PRESETS.ProtonPass.providerId}
    <DirectImportLauncher vault={workflow.vault} {busy} intent={OpenCompanionLauncherIntent.ProtonPassImport} />
  {/if}

  <div class="space-y-3">
      <ImportFilePicker
        label={workflow.vault.t(messages.fileLabel)}
        action={workflow.vault.t(selectedFile.kind === ImportFileSelectionKind.Selected ? I18N_KEYS.PasswordImportChangeFile : I18N_KEYS.PasswordImportChooseFile)}
        filename={selectedFile.kind === ImportFileSelectionKind.Selected ? selectedFile.file.name : ''}
        {accept}
        disabled={busy}
        testId={fileTestId}
        onchange={selectFile}
      />
      {#if workflow.format === PasswordImportFormat.PasswordCapable && selectedFile.kind === ImportFileSelectionKind.Selected}
        <label class="block space-y-1 text-sm font-medium text-foreground">
          <span>{workflow.vault.t(I18N_KEYS.PasswordImportFilePassword)}</span>
          <input
            {@attach passwordField.attach}
            type="password"
            autocomplete="off"
            data-testid={`${providerId}-export-password`}
            disabled={busy}
            class="block w-full rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground"
          />
          <span class="block text-xs font-normal text-muted-foreground">
            {workflow.vault.t(workflow.passwordHint)}
          </span>
        </label>
      {/if}

      <div class="@container">
        <div class="grid gap-3 @min-[32rem]:grid-cols-[1.2fr_1fr]">
          <section class="border border-border bg-background/40 p-4">
            <h3 class="mb-2 text-sm font-semibold">{workflow.vault.t(messages.exportHintTitle)}</h3>
            <ol class="grid gap-1.5">
              {#each (providerId === 'onepassword' ? workflow.vault.t(I18N_KEYS.PasswordImportOneSteps).split('\n') : workflow.vault.t(messages.exportHint).split(' → ')) as step, index (step)}
                <li class="flex gap-2 text-xs leading-relaxed"><span class="grid size-5 shrink-0 place-items-center border border-border font-mono">{index + 1}</span>{step}</li>
              {/each}
            </ol>
          </section>
          <aside class="flex items-start gap-2 border border-muted-foreground/50 bg-background/60 p-4">
            <TriangleAlert class="size-5 shrink-0" />
            <div><h3 class="text-sm font-semibold">{workflow.vault.t(providerId === 'onepassword' ? I18N_KEYS.PasswordImportPlain : I18N_KEYS.PasswordImportSafety)}</h3><p class="mt-1 text-xs leading-relaxed text-muted-foreground">{workflow.vault.t(providerId === 'onepassword' ? I18N_KEYS.PasswordImportOnepuxCleanup : I18N_KEYS.PasswordImportCleanup)}</p></div>
          </aside>
        </div>
      </div>

      <div class="mt-6 flex flex-wrap items-center gap-3 border-t border-border pt-4">
      <Button class="order-last ml-auto"
        data-testid={`${providerId}-import-submit`}
        disabled={selectedFile.kind === ImportFileSelectionKind.NotSelected || busy}
        onclick={() => void importFile()}
      >
        <Upload class="size-4" />
        {busy
          ? workflow.vault.t(messages.importing)
          : workflow.vault.t(messages.import)}
      </Button>
      {#if selectedFile.kind === ImportFileSelectionKind.NotSelected}
        <span class="text-xs text-muted-foreground">{workflow.vault.t(I18N_KEYS.PasswordImportFileHint)}</span>
      {/if}
      </div>

      {#if isImporting}
        <ImportProgress
          vault={workflow.vault}
          testId={`${panelTestId}-progress`}
        />
      {/if}

      {#if error}
        <p role="alert" class="text-sm text-destructive" data-testid={`${providerId}-import-error`}>
          {error}
        </p>
      {/if}

      <PasswordImportReport
        vault={workflow.vault}
        importedKey={messages.resultImported}
        skippedKey={messages.resultSkipped}
        testId={`${providerId}-import-result`}
        result={result.kind === PasswordImportOutcomeKind.Completed ? result.result : false}
      />
  </div>
</div>
