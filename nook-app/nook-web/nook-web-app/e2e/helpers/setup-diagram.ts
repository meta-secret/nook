import { expect, type Locator } from '@playwright/test'
import { en as enLocale, ru as ruLocale } from '../../tests/fixtures/locales'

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
  await checkCloudPreview(diagram)
}

export async function checkCloudPreview(diagram: Locator) {
  const guide = enLocale.first_run.guide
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

export async function checkWelcomePrinciples(
  welcome: Locator,
  guide: typeof enLocale.first_run.guide,
) {
  const caption = welcome.getByTestId('welcome-principles')
  await expect(caption).toBeVisible()
  await expect(caption.locator('p')).toHaveText([
    guide.faq_intro,
    guide.faq_encryption,
  ])
  for (const text of [guide.hosted_sync, guide.nook_sync]) {
    await expect(welcome.getByText(text, { exact: true })).toHaveCount(0)
  }
  const icons = caption.locator('span[aria-hidden="true"] svg')
  await expect(icons).toHaveCount(2)
  const row = async (index: number) => {
    const icon = icons.nth(index)
    await expect(icon).toBeVisible()
    const right = await icon.evaluate((el) => el.getBoundingClientRect().right)
    const text = await caption.locator('p').nth(index).evaluate((el) => {
      const { left, top, bottom } = el.getBoundingClientRect()
      return { left, top, bottom }
    })
    expect(right).toBeLessThan(text.left)
    return text
  }
  const first = await row(0)
  const second = await row(1)
  expect(first.left).toBe(second.left)
  expect(first.bottom).toBeLessThan(second.top)
}

export async function checkPasswordlessHeading(
  welcome: Locator,
  copy: typeof enLocale.first_run,
) {
  const guide = welcome.getByRole('figure').getByTestId('welcome-passwordless')
  const heading = guide.getByRole('heading', {
    level: 2,
    name: copy.passwordless_login,
  })
  const lead = guide.getByText(copy.no_password, { exact: true })
  await expect(welcome.locator('#passwordless-login-heading')).toHaveCount(1)
  await expect(welcome.locator('#passwordless-login-hint')).toHaveCount(1)
  await expect(guide.getByText(copy.passkey_explanation)).toBeVisible()
  await expect(heading).toBeVisible()
  await expect(lead).toBeVisible()
  const end = await guide.evaluate((el) => el.getBoundingClientRect().bottom)
  const selector = welcome.getByTestId('welcome-new')
  expect(await selector.evaluate((el) => el.getBoundingClientRect().top)).toBeGreaterThanOrEqual(end)
  const bottom = await heading.evaluate((el) => el.getBoundingClientRect().bottom)
  expect(await lead.evaluate((el) => el.getBoundingClientRect().top)).toBeGreaterThanOrEqual(bottom)
}

export async function checkRussianDiagram(diagram: Locator) {
  const welcome = diagram.page().getByTestId('first-vault-start')
  await checkPasswordlessHeading(welcome, ruLocale.first_run)
  await diagram.page().setViewportSize({ width: 320, height: 640 })
  await checkWelcomePrinciples(diagram, ruLocale.first_run.guide)
  await checkPasswordlessHeading(welcome, ruLocale.first_run)
  await expect(diagram.getByTestId('welcome-how-it-works')).toHaveCount(0)
  await expect(diagram.getByTestId('welcome-explanation')).toHaveCount(0)
  await checkDiagramCaptions(diagram, ruLocale.first_run.guide)
}

export async function checkDiagramCaptions(
  diagram: Locator,
  guide: typeof enLocale.first_run.guide,
) {
  for (const side of ['source', 'destination']) {
    const device = diagram.locator('.location.' + side)
    await expect(device.getByRole('img')).toBeVisible()
    await expect(device.locator('button, [role="button"], [tabindex], .location-label svg')).toHaveCount(0)
    await device.locator('.location-label').click()
    await expect(diagram.getByRole('region', { name: guide.detail_device })).toHaveCount(0)
    await expect(diagram.getByRole('region', { name: guide.detail_others })).toHaveCount(0)
  }
  const connectors = diagram.locator('.connector')
  await expect(connectors).toHaveCount(2)
  for (const connector of [connectors.first(), connectors.last()]) {
    await expect(connector).toBeVisible()
    // Each tick is spaced 8px apart. Leave room for more than two intervals.
    await expect
      .poll(() => connector.evaluate((el) => el.getBoundingClientRect().width))
      .toBeGreaterThan(16)
  }
  for (const caption of [
    guide.my_device,
    guide.my_own_cloud,
    guide.another_device,
  ]) {
    const label = diagram.getByText(caption, { exact: true })
    await expect(label).toBeVisible()
    const fits = await label.evaluate((el) => {
      const range = document.createRange()
      range.selectNodeContents(el)
      const text = range.getBoundingClientRect()
      const column = el.closest('.location')?.getBoundingClientRect()
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
      while (walker.nextNode()) {
        const node = walker.currentNode
        for (const word of (node.textContent ?? '').matchAll(/\S+/g)) {
          range.setStart(node, word.index)
          range.setEnd(node, word.index + word[0].length)
          if (range.getClientRects().length !== 1) return false
        }
      }
      return (
        !!column &&
        text.left >= Math.max(0, column.left) &&
        text.right <= Math.min(window.innerWidth, column.right)
      )
    })
    expect(fits, caption).toBe(true)
  }
}
