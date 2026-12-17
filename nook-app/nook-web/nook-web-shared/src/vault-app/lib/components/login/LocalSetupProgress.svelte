<script lang="ts">
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupSubProgress from './SetupSubProgress.svelte'
  import { LocalSetupTrack } from './local-setup-step'

  let {
    vault,
    track,
    current,
    completedThrough = 0,
    pending = false,
    pendingLabel = '',
    navigation,
  }: {
    vault: VaultState
    track: LocalSetupTrack
    current: 1 | 2 | 3
    completedThrough?: number
    pending?: boolean
    pendingLabel?: string
    /** Back control that shares the row with the sub-step progress. */
    navigation?: Snippet
  } = $props()
  const labels = $derived.by(() => {
    const protect = vault.t(I18N_KEYS.FirstRunGuideProtectDevice)
    switch (track) {
      case LocalSetupTrack.Storage:
        return [protect, vault.t(I18N_KEYS.FirstRunGuideChooseStorage)]
      case LocalSetupTrack.ExtensionStorage:
        return [
          protect,
          vault.t(I18N_KEYS.FirstRunGuideExtension),
          vault.t(I18N_KEYS.FirstRunGuideChooseStorage),
        ]
      case LocalSetupTrack.Vault:
        return [
          protect,
          vault.t(I18N_KEYS.FirstRunVaultCreate),
          vault.t(I18N_KEYS.FirstRunGuideReadyDevice),
        ]
    }
  })
</script>

<SetupSubProgress
  {vault}
  label={vault.t(I18N_KEYS.FirstRunGuideLocalAccess)}
  {labels}
  {current}
  compactCurrent={track !== LocalSetupTrack.Vault && current === labels.length}
  testId="local-setup-progress"
  {completedThrough}
  {pending}
  {pendingLabel}
  {...navigation ? { navigation } : {}}
/>
