import { expect, type Locator } from '@playwright/test'
import { en as enLocale } from '../../tests/fixtures/locales'

export async function checkSetupDiagram(diagram: Locator) {
  const syncLabel = diagram.getByText(
    enLocale.first_run.local_first.optional_sync,
  )
  const locks = diagram.locator('.connector .transfer svg')
  await expect(syncLabel).toBeVisible()
  await expect(locks).toHaveCount(2)
  await expect(locks.first()).toBeVisible()
  await expect(locks.last()).toBeVisible()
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
  const cloud = diagram.getByRole('button', {
    name: guide.my_own_cloud + ' ' + guide.cloud_examples,
  })
  await expect(cloud).toBeVisible()
  await expect(cloud).toHaveText(guide.my_own_cloud)
  await cloud.press('Enter')
  await expect(diagram.getByText(guide.detail_cloud)).toBeVisible()
  const sync = diagram.getByRole('radio', { name: guide.my_cloud })
  const offline = diagram.getByRole('radio', { name: guide.detail_offline })
  await expect(diagram.getByRole('radio')).toHaveCount(2)
  await expect(sync).toBeChecked()
  await expect(locks).toHaveCount(2)
  await offline.check()
  await expect(locks).toHaveCount(0)
  await expect(syncLabel).toHaveCount(0)
  await expect(diagram.getByRole('status')).toContainText(guide.detail_local)
  await sync.check()
  await expect(syncLabel).toBeVisible()
  await expect(locks).toHaveCount(2)
  await expect(diagram.getByRole('status')).toContainText(guide.detail_sync)
  await diagram.getByRole('button', { name: guide.detail_close }).click()
  await expect(cloud).toBeFocused()
}
