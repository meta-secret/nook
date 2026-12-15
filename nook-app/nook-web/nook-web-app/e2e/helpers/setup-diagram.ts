import { expect, type Locator } from '@playwright/test'
import { en as enLocale } from '../../tests/fixtures/locales'

export async function checkSetupDiagram(diagram: Locator) {
  const devices = diagram.getByRole('img')
  await expect(devices).toHaveCount(2)
  await expect(devices.first()).toHaveAccessibleName('Encrypted vault copy')
  await expect(devices.last()).toHaveAccessibleName(
    'Each device can sync its own encrypted vault copy through your cloud.',
  )
  const guide = enLocale.first_run.guide
  const device = diagram.getByRole('button', { name: guide.my_device })
  await device.press('Enter')
  const detail = diagram.getByRole('region', { name: guide.detail_device })
  await expect(
    detail.getByText(enLocale.first_run.diagram_passkey),
  ).toBeVisible()
  await expect(detail.getByText(guide.detail_unlock_app)).toBeVisible()
  await expect(detail.getByText(guide.detail_keyring)).toBeVisible()
  await detail.getByRole('button', { name: guide.detail_close }).click()
  await expect(device).toBeFocused()
  const cloud = diagram.getByRole('switch', { name: guide.detail_cloud })
  await expect(cloud).toBeChecked()
  await expect(cloud).toHaveText(guide.my_own_cloud)
  await expect(cloud).toHaveAccessibleDescription(
    [guide.my_own_cloud, guide.cloud_examples, guide.detail_sync].join(' '),
  )
  await cloud.press('Space')
  await expect(cloud).not.toBeChecked()
  await expect(cloud).toHaveText(guide.detail_offline)
  await expect(cloud).toBeFocused()
  await cloud.press('Enter')
  await expect(cloud).toBeChecked()
  await expect(cloud).toHaveText(guide.my_own_cloud)
}
