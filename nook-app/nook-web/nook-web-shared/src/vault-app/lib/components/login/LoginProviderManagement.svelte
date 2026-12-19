<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import ProviderPicker from '$lib/components/ProviderPicker.svelte'
  import SetupDockBack from './SetupDockBack.svelte'
  import FirstRunDiagram from '$lib/components/login/FirstRunDiagram.svelte'
  import { firstRunRecoveryDiagram } from '$lib/components/login/first-run-diagram'
  import type { ProviderKind } from '$lib/auth/providers'
  import { SentinelGenesisPhase } from '$app-wasm'

  import type { VaultState } from '$lib/vault.svelte'
  import { LocalFolderPickerRow } from './login-provider-management-state'

  let {
    vault,
    addingProvider = false,
    guidedBackup = false,
    onBeginSetup,
    onCancelAddProvider,
  }: {
    vault: VaultState
    addingProvider?: boolean
    guidedBackup?: boolean
    onBeginSetup: (kind: ProviderKind) => void
    onCancelAddProvider?: () => void
  } = $props()

  /** A Sentinel vault delivering its shares cannot use a local folder. */
  const localFolderRow = $derived(
    LocalFolderPickerRow.of(
      vault.sentinelGenesisPhase === SentinelGenesisPhase.DeliveringShares,
    ),
  )
</script>

<div class="space-y-4" data-testid="login-provider-setup">
  {#if addingProvider && onCancelAddProvider}
    <SetupDockBack
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="cancel-add-provider-btn"
      onBack={() => onCancelAddProvider()}
    />
  {/if}

  <div class="space-y-1">
    <h2 id={guidedBackup || addingProvider ? "login-access-heading" : ""} tabindex="-1" class={guidedBackup ? "setup-title" : "text-sm font-semibold text-foreground"}>
      {#if addingProvider}
        {vault.t(I18N_KEYS.OnboardingAddProvider)}
      {:else if guidedBackup}
        {vault.t(I18N_KEYS.ExistingBackupPick)}
      {:else}
        {vault.t(I18N_KEYS.FirstRunRestorePick)}
      {/if}
    </h2>
    <p class="text-sm text-muted-foreground text-pretty">
      {#if addingProvider}
        {vault.t(I18N_KEYS.OnboardingAnotherProvider)}
      {:else if guidedBackup}
        {vault.t(I18N_KEYS.ExistingBackupPickHint)}
      {:else}
        {vault.t(I18N_KEYS.FirstRunRestoreBody)}
      {/if}
    </p>
  </div>

  {#if !addingProvider && !guidedBackup}
    <div class="recovery-steps">
      <FirstRunDiagram diagram={firstRunRecoveryDiagram(vault)} />
    </div>
  {/if}

  <ProviderPicker
    {vault}
    onSelect={onBeginSetup}
    existingBackup={guidedBackup}
    localFolder={localFolderRow}
  />
  {#if guidedBackup}
    <p class="text-sm text-pretty text-muted-foreground">{vault.t(I18N_KEYS.ExistingBackupIcloudInviteHint)}</p>
  {/if}
</div>

<style>
  @media (width < 48rem) {
    .recovery-steps {
      container-type: inline-size;
      padding-block: 0.5rem;
    }
    .recovery-steps :global(figure) {
      padding-inline: min(2rem, 8cqw);
    }
    .recovery-steps :global(figure > div > span:last-child) {
      width: min(6rem, 31cqw);
      overflow-wrap: anywhere;
    }
  }
</style>
