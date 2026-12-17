<script lang="ts">
  import { SetupDiagramTarget } from './setup-detail'
  import type { SetupCloudBrand } from './setup-cloud-service'
  import type { Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import SetupWorkspace from './SetupWorkspace.svelte'

  let {
    vault,
    connected = false,
    step,
    target,
    choosingSync = false,
    localReady = false,
    selectedCloud,
    deviceCount = 0,
    inviteReady = false,
    complete = false,
    joinedDeviceName,
    vaultActions,
    navigation,
    children,
  }: {
    vault: VaultState
    connected?: SetupCloudBrand | false
    step: 1 | 2 | 3
    target?: SetupDiagramTarget
    choosingSync?: boolean
    localReady?: boolean
    selectedCloud?: string
    deviceCount?: number
    inviteReady?: boolean
    complete?: boolean
    joinedDeviceName?: string
    vaultActions?: Snippet
    navigation?: Snippet
    children?: Snippet
  } = $props()

  const stageTarget = $derived.by(() => {
    switch (step) {
      case 1: return SetupDiagramTarget.Device
      case 2: return SetupDiagramTarget.Cloud
      case 3: return SetupDiagramTarget.Others
    }
  })
  const joinedLabel = $derived.by(() => {
    const device = joinedDeviceName?.trim()
    if (!device) return vault.t(I18N_KEYS.FirstRunGuideDeviceJoined)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunGuideNamedDeviceJoined,
      replacements: { device },
    }
    return vault.t(request)
  })
  const membership = $derived.by(() => {
    if (deviceCount < 2) return ''
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.FirstRunGuideDevicesLinked,
      replacements: { count: String(deviceCount) },
    }
    return vault.t(request)
  })
  const labels = $derived([
    vault.t(
      localReady || complete || step > 1
        ? I18N_KEYS.FirstRunGuideDeviceReady
        : I18N_KEYS.FirstRunGuideLocalAccess,
    ),
    ((complete || step === 3) && selectedCloud?.trim()) ||
      vault.t(I18N_KEYS.FirstRunGuideCloudSync),
    complete
      ? joinedLabel
      : vault.t(
          inviteReady
            ? vault.issuedEnrollment && vault.issuedEnrollment.driveAccount
              ? I18N_KEYS.AddDevicePhraseReady
              : I18N_KEYS.FirstRunGuideLinkReady
            : I18N_KEYS.FirstRunGuideSecondDevice,
        ),
  ])
</script>

<SetupWorkspace
  target={target ?? stageTarget}
  {connected}
  {...navigation ? { navigation } : {}}
  {vault}
  {labels}
  {step}
  {complete}
  {choosingSync}
  {localReady}
  {...children ? { children } : {}}
  {...vaultActions ? { vaultActions } : {}}
  {membership}
/>
