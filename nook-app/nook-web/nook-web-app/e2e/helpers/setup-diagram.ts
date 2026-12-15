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
  const cloud = diagram.getByRole('group', {
    name: guide.my_own_cloud + ' ' + guide.cloud_examples,
  })
  await expect(cloud).toBeVisible()
  await expect(cloud).toHaveText(guide.my_own_cloud)
  await expect(
    diagram.getByRole('radiogroup', { name: guide.detail_cloud }),
  ).toBeVisible()
  await expect(diagram.getByText(guide.detail_cloud)).toHaveCount(0)
  const sync = diagram.getByRole('radio', { name: guide.my_cloud })
  const offline = diagram.getByRole('radio', { name: guide.detail_offline })
  await expect(diagram.getByRole('radio')).toHaveCount(2)
  await expect(sync).toBeChecked()
  await sync.press('ArrowLeft')
  await expect(offline).toBeChecked()
  await expect(
    diagram.getByRole('group', { name: guide.detail_offline }),
  ).toBeVisible()
  await sync.click()
  await expect(sync).toBeChecked()
  await expect(cloud).toBeVisible()
}
