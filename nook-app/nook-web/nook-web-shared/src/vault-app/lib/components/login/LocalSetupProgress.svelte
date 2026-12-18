<script lang="ts">
  import { Shield, Flag } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupSubProgress from './SetupSubProgress.svelte'
  import { localSetupPosition, LocalSetupStep } from './local-setup-step'
  import { NO_SETUP_METER } from './setup-shell'

  let {
    vault,
    step,
    pending = false,
    pendingLabel = '',
    navigation,
  }: {
    vault: VaultState
    step: LocalSetupStep
    pending?: boolean
    pendingLabel?: string
    /** Back control that shares the row with the sub-step progress. */
    navigation?: Snippet
  } = $props()
  const position = $derived(localSetupPosition(step))
  const labels = $derived([
    vault.t(I18N_KEYS.FirstRunGuideProtectDevice),
    vault.t(I18N_KEYS.FirstRunGuideChooseStorage),
  ])
</script>

<SetupSubProgress
  icons={[Shield, Flag]}
  {vault}
  label={vault.t(I18N_KEYS.FirstRunGuideLocalAccess)}
  {labels}
  current={position.current}
  {...step === LocalSetupStep.Storage ? { meter: NO_SETUP_METER } : {}}
  testId="local-setup-progress"
  completedThrough={position.completedThrough}
  {pending}
  {pendingLabel}
  {...navigation ? { navigation } : {}}
/>
