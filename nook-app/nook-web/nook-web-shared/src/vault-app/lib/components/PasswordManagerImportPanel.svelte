<script lang="ts">
  import { NativeVaultStorageFailure } from '$lib/runtime/storage-failure'
  import { SecretFailurePresentation } from '$lib/vault/secret-operation-failure'
  import { onDestroy, tick } from 'svelte'
  import { I18N_KEYS, type I18nKey, type PasswordImportMessageKeys } from '../../../generated/i18n-keys'
  import type { PasswordFileImportInput } from '$lib/vault/secret-imports.svelte'
  import { Archive, FileSpreadsheet, Upload } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { Card, CardContent } from '$lib/components/ui/card'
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

  <Card class="gap-0 border-border/60 bg-card py-0">
    <CardContent class="space-y-4 p-4 sm:p-5">
      <div class="flex items-start gap-3">
        {#if workflow.format !== PasswordImportFormat.Text}
          <Archive class="mt-0.5 size-5 shrink-0 text-primary" />
        {:else}
          <FileSpreadsheet class="mt-0.5 size-5 shrink-0 text-primary" />
        {/if}
        <div class="space-y-1 text-sm">
          <p class="font-medium text-foreground">
            {workflow.vault.t(messages.exportHintTitle)}
          </p>
          <p class="text-muted-foreground">
            {workflow.vault.t(messages.exportHint)}
          </p>
        </div>
      </div>

      <label class="block space-y-2 text-sm font-medium text-foreground">
        <span>{workflow.vault.t(messages.fileLabel)}</span>
        <input
          type="file"
          {accept}
          data-testid={fileTestId}
          disabled={busy}
          onchange={selectFile}
          class="block w-full rounded-lg border border-border bg-background px-3 py-2 text-sm file:mr-3 file:rounded-md file:border-0 file:bg-muted file:px-3 file:py-1.5 file:text-sm file:font-medium file:text-foreground"
        />
      </label>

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

      <p class="text-xs text-muted-foreground">
        {workflow.vault.t(messages.supportedTypes)}
      </p>

      <Button
        data-testid={`${providerId}-import-submit`}
        disabled={selectedFile.kind === ImportFileSelectionKind.NotSelected ||
          busy}
        onclick={() => void importFile()}
      >
        <Upload class="size-4" />
        {busy
          ? workflow.vault.t(messages.importing)
          : workflow.vault.t(messages.import)}
      </Button>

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
    </CardContent>
  </Card>
</div>
