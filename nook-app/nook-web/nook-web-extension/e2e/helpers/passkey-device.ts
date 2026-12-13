import { expect, type Page } from '@playwright/test'

export enum PasskeyDeviceEntrySurfaceKind {
  CompanionHome = 'companion-home',
  PasskeyUnlock = 'unlock',
  InitialSetup = 'initial-setup',
  Waiting = 'waiting',
  Ambiguous = 'ambiguous',
}

export type PasskeyDeviceEntrySurfaceObservation = {
  readonly companionHomeVisible: boolean
  readonly passkeyUnlockVisible: boolean
  readonly initialSetupVisible: boolean
}

export function classifyPasskeyDeviceEntrySurface(
  observation: PasskeyDeviceEntrySurfaceObservation,
): PasskeyDeviceEntrySurfaceKind {
  const visibleSurfaceCount = [
    observation.companionHomeVisible,
    observation.passkeyUnlockVisible,
    observation.initialSetupVisible,
  ].filter((isVisible) => isVisible).length
  if (visibleSurfaceCount === 0) return PasskeyDeviceEntrySurfaceKind.Waiting
  if (visibleSurfaceCount > 1) return PasskeyDeviceEntrySurfaceKind.Ambiguous
  if (observation.companionHomeVisible) {
    return PasskeyDeviceEntrySurfaceKind.CompanionHome
  }
  if (observation.passkeyUnlockVisible) {
    return PasskeyDeviceEntrySurfaceKind.PasskeyUnlock
  }
  return PasskeyDeviceEntrySurfaceKind.InitialSetup
}

export async function ensurePasskeyProtectedPopup(
  popupPage: Page,
): Promise<void> {
  const companionHome = popupPage.getByTestId('extension-toolbar-menu')
  const passkeyUnlock = popupPage.getByTestId('device-protection-unlock-btn')
  const initialSetup = popupPage.getByTestId(
    'device-protection-create-new-choice',
  )
  const surfaces = companionHome
    .or(passkeyUnlock)
    .or(initialSetup)
    .filter({ visible: true })
  await expect(surfaces.first()).toBeVisible({ timeout: 45_000 })
  const visibleIds = await surfaces.evaluateAll((elements) =>
    elements.map((element) => element.getAttribute('data-testid')),
  )
  const surfaceObservation: PasskeyDeviceEntrySurfaceObservation = {
    companionHomeVisible: visibleIds.includes('extension-toolbar-menu'),
    passkeyUnlockVisible: visibleIds.includes('device-protection-unlock-btn'),
    initialSetupVisible: visibleIds.includes(
      'device-protection-create-new-choice',
    ),
  }
  const entrySurface = classifyPasskeyDeviceEntrySurface(surfaceObservation)
  if (entrySurface === PasskeyDeviceEntrySurfaceKind.Waiting) {
    throw new Error(
      'Extension popup did not expose a device-protection surface.',
    )
  }
  if (entrySurface === PasskeyDeviceEntrySurfaceKind.Ambiguous) {
    throw new Error(
      'Extension popup exposed multiple device-protection surfaces.',
    )
  }
  if (entrySurface === PasskeyDeviceEntrySurfaceKind.CompanionHome) return
  if (entrySurface === PasskeyDeviceEntrySurfaceKind.PasskeyUnlock) {
    await passkeyUnlock.click()
    await expect(companionHome).toBeVisible({ timeout: 45_000 })
    return
  }

  await initialSetup.click()
  await popupPage.getByTestId('device-protection-setup-btn').click()
  await expect(companionHome).toBeVisible({ timeout: 45_000 })
}
