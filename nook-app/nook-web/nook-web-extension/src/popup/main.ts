import { mount } from 'svelte'
import type { ComponentProps, MountOptions } from 'svelte'
import { extensionLocaleCatalog } from '../lib/i18n'
import { OpenCompanionLauncherIntent } from '../../../nook-web-shared/src/extension/companion-launcher-message'
import {
  ExtensionSessionDeviceStateKind,
  DeviceProtectionStatus,
  type ExtensionSessionDeviceState,
  extensionWasmRuntime,
} from '../lib/nook-wasm'
import { retryClosedExtensionSessionOnce } from '../lib/extension-runtime-retry'
import PopupApp from './PopupApp.svelte'
import PopupInitializationFailure from './PopupInitializationFailure.svelte'
import { PopupInitializationPhase } from './popup-app-state'
import './popup.css'

async function main() {
  const target = document.getElementById('app')
  if (!target) return

  const searchParams = new URLSearchParams(window.location.search)
  const i18n = await extensionLocaleCatalog.initializeExtensionI18n()

  const [launcherIntentValue = ''] = searchParams.getAll('intent')
  let launcherIntent: OpenCompanionLauncherIntent
  switch (launcherIntentValue) {
    case OpenCompanionLauncherIntent.ProtonPassImport:
      launcherIntent = OpenCompanionLauncherIntent.ProtonPassImport
      break
    case OpenCompanionLauncherIntent.BitwardenImport:
      launcherIntent = OpenCompanionLauncherIntent.BitwardenImport
      break
    case OpenCompanionLauncherIntent.Pair:
      launcherIntent = OpenCompanionLauncherIntent.Pair
      break
    case OpenCompanionLauncherIntent.PilotAuth:
      launcherIntent = OpenCompanionLauncherIntent.PilotAuth
      break
    default:
      launcherIntent = OpenCompanionLauncherIntent.Default
      break
  }

  let initializationPhase = PopupInitializationPhase.PairingState
  try {
    const { protectionStatus, activeSessionDevice } =
      await retryClosedExtensionSessionOnce(async () => {
        initializationPhase = PopupInitializationPhase.DeviceProtectionStatus
        const protectionStatus =
          await extensionWasmRuntime.extensionDeviceProtectionStatus()
        initializationPhase = PopupInitializationPhase.ActiveSessionDevice
        const activeSessionDevice: ExtensionSessionDeviceState =
          protectionStatus === DeviceProtectionStatus.Unlocked
            ? await extensionWasmRuntime.extensionSessionDevice()
            : { kind: ExtensionSessionDeviceStateKind.Locked }
        return { protectionStatus, activeSessionDevice }
      })

    const nookTypedArgs0_2: MountOptions<ComponentProps<typeof PopupApp>> = {
      target,
      props: {
        i18n,
        launcherIntent,
        protectionStatus,
        activeSessionDevice,
      },
    }
    initializationPhase = PopupInitializationPhase.AppMount
    mount(PopupApp, nookTypedArgs0_2)
  } catch {
    const failureMountOptions: MountOptions<
      ComponentProps<typeof PopupInitializationFailure>
    > = {
      target,
      props: { i18n, phase: initializationPhase },
    }
    mount(PopupInitializationFailure, failureMountOptions)
  }
}

void main()
