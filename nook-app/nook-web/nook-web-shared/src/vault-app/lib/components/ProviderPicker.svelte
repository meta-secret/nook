<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { ReplicationSupport } from '$app-wasm'

  import { Archive, Cloud, FolderOpen } from '@lucide/svelte'
  import GoogleDriveMark from '$lib/components/provider-marks/GoogleDriveMark.svelte'
  import ICloudMark from '$lib/components/provider-marks/ICloudMark.svelte'
  import type { ProviderKind } from '$lib/auth/providers'
  import { provider_kind_replication_capability } from '$lib/vault/architecture-model'
  import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
  import { PickerRow } from '$lib/components/provider-picker-state'
  import { cloudKitRuntime } from '$lib/auth/icloud/cloudkit-runtime'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    onSelect,
    localFolder,
    existingBackup = false,
  }: {
    vault: VaultState
    onSelect: (kind: ProviderKind) => void
    /** A fresh backup search can only offer sources with a discoverable existing target. */
    existingBackup?: boolean
    /** Whether the Local folder row is offered. */
    localFolder: PickerRow
  } = $props()

  const iCloud = {
    kind: ProviderSetupKinds.ICLOUD,
    mark: ICloudMark,
    testId: 'provider-option-icloud',
    label: I18N_KEYS.ProviderPickerIcloud,
    description: I18N_KEYS.ProviderPickerIcloudDesc,
  }
  const cloudOptions = [
    {
      kind: ProviderSetupKinds.GOOGLE_DRIVE,
      mark: GoogleDriveMark,
      testId: 'provider-option-oauth-file',
      label: I18N_KEYS.ProviderPickerGoogleDrive,
      description: I18N_KEYS.ProviderPickerGoogleDriveDesc,
    },
    iCloud,
    {
      kind: ProviderSetupKinds.GITHUB,
      mark: Cloud,
      testId: 'provider-option-github',
      label: I18N_KEYS.ProviderPickerGithub,
      description: I18N_KEYS.ProviderPickerGithubDesc,
    },
    {
      kind: ProviderSetupKinds.S3,
      mark: Archive,
      testId: 'provider-option-s3',
      label: I18N_KEYS.ProviderPickerS3,
      description: I18N_KEYS.ProviderPickerS3Desc,
    },
  ]
  const optionClass = $derived(existingBackup
    ? 'flex min-h-16 w-full min-w-0 items-center gap-3 rounded-[var(--button-radius-compact)] bg-card px-4 py-3 text-start hover:bg-accent focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring'
    : 'flex min-w-0 w-full max-w-full items-center gap-3 overflow-hidden rounded-[var(--button-radius-compact)] border border-border bg-muted/30 px-3 py-2.5 text-left transition-colors hover:border-primary/30 hover:bg-accent')
  const iconClass = $derived(existingBackup ? 'size-5 shrink-0 text-foreground' : 'size-4 shrink-0 text-foreground')
  const detailClass = $derived(existingBackup
    ? 'mt-1 block text-sm leading-5 text-pretty text-muted-foreground [overflow-wrap:anywhere]'
    : 'block truncate text-xs text-muted-foreground')
  const localFolderUnavailable = $derived(!vault.localFolderBackupSupported)
  /** Brave ships folder access switched off; say where to turn it on. */
  const localFolderUnavailableText = $derived(
    vault.t(
      cloudKitRuntime.isBraveBrowser()
        ? I18N_KEYS.ProviderPickerLocalFolderUnavailableBrave
        : I18N_KEYS.ProviderPickerLocalFolderUnavailableDesc,
    ),
  )
  /** Rust's capability for the kind decides whether this vault's
   * replication can use it; the DOM takes the answer as `disabled`. */
  function blocked(kind: ProviderKind): boolean {
    const capability = provider_kind_replication_capability(kind)
    try {
      switch (capability.supports(vault.draftReplicationType)) {
        case ReplicationSupport.Supported:
          return false
        case ReplicationSupport.Unsupported:
          return true
      }
    } finally {
      capability.free()
    }
  }
</script>

<fieldset class="min-w-0 w-full max-w-full space-y-2">
  <legend class="sr-only"
    >{vault.t(I18N_KEYS.ProviderPickerChooseProvider)}</legend
  >
  <ul
    class={existingBackup ? "min-w-0 space-y-3" : "min-w-0 w-full max-w-full space-y-1.5 overflow-hidden"}
    data-testid="provider-picker-list"
  >
    {#if localFolder === PickerRow.Offered}
      {@const unsupported = blocked(ProviderSetupKinds.LOCAL_FOLDER)}
      <li class="min-w-0 max-w-full">
        <Button
          variant="plain"
          class="{optionClass} disabled:cursor-not-allowed disabled:border-border disabled:bg-muted/10 disabled:opacity-60 disabled:hover:bg-muted/10"
          data-testid="provider-option-local-folder"
          disabled={localFolderUnavailable || unsupported}
          onclick={() =>
            !localFolderUnavailable && !unsupported &&
            onSelect(ProviderSetupKinds.LOCAL_FOLDER)}
        >
          <FolderOpen class={iconClass} />
          <span class="min-w-0 flex-1">
            <span class="block font-semibold text-foreground" class:text-sm={!existingBackup}
              >{vault.t(I18N_KEYS.ProviderPickerLocalFolder)}</span
            >
            <span
              class={detailClass}
              data-testid="provider-option-local-folder-desc"
              {...localFolderUnavailable
                ? { title: localFolderUnavailableText }
                : {}}
            >
              {#if localFolderUnavailable}
                {localFolderUnavailableText}
              {:else if unsupported}
                {vault.t(I18N_KEYS.ProviderPickerUnsupportedReplicationDesc)}
              {:else}
                {vault.t(I18N_KEYS.ProviderPickerLocalFolderDesc)}
              {/if}
            </span>
          </span>
        </Button>
      </li>
    {/if}
    {#each cloudOptions as option (option.testId)}
      {#if !existingBackup || option !== iCloud}
        {@const unsupported = blocked(option.kind)}
        <li class="min-w-0 max-w-full">
          <Button
            variant="plain"
            class={optionClass}
            data-testid={option.testId}
            disabled={unsupported}
            onclick={() => !unsupported && onSelect(option.kind)}
          >
            <option.mark class={iconClass} />
            <span class="min-w-0 flex-1">
              <span class="block font-semibold text-foreground" class:text-sm={!existingBackup}
                >{vault.t(option.label)}</span
              >
              <span class={detailClass}>
                {#if unsupported}
                  {vault.t(I18N_KEYS.ProviderPickerUnsupportedReplicationDesc)}
                {:else}
                  {vault.t(option.description)}
                {/if}
              </span>
            </span>
          </Button>
        </li>
      {/if}
    {/each}
  </ul>
</fieldset>
