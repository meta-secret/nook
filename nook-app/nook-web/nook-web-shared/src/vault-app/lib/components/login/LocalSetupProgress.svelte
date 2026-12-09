<script lang="ts">
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupSubProgress from './SetupSubProgress.svelte'

  let {
    vault,
    current,
    choosingStorage = false,
    completedThrough = 0,
    pending = false,
    pendingLabel = '',
    navigation,
  }: {
    vault: VaultState
    current: 1 | 2 | 3
    choosingStorage?: boolean
    completedThrough?: number
    pending?: boolean
    pendingLabel?: string
    /** Back control that shares the row with the sub-step progress. */
    navigation?: Snippet
  } = $props()
  const labels = $derived([
    vault.t(I18N_KEYS.FirstRunGuideProtectDevice),
    ...(choosingStorage
      ? [vault.t(I18N_KEYS.FirstRunGuideChooseStorage)]
      : [
          vault.t(I18N_KEYS.FirstRunVaultCreate),
          vault.t(I18N_KEYS.FirstRunGuideReadyDevice),
        ]),
  ])
</script>

<SetupSubProgress
  {vault}
  label={vault.t(I18N_KEYS.FirstRunGuideLocalAccess)}
  {labels}
  {current}
  testId="local-setup-progress"
  completedThrough={current === 3 ? 3 : completedThrough}
  {pending}
  {pendingLabel}
  {...navigation ? { navigation } : {}}
/>
