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
  copy: typeof enLocale.first_run,
) {
  const caption = welcome.getByTestId('welcome-principles')
  const headings = caption.getByRole('heading', { level: 2 })
  const descriptions = caption.locator('p')
  const icons = caption.locator('svg[aria-hidden="true"]')
  await expect(caption).toBeVisible()
  await expect(headings).toHaveText([
    copy.passwordless_login,
    copy.device_keys_title,
    copy.encrypted_sync_title,
  ])
  await expect(descriptions).toHaveText([
    copy.passwordless_description,
    copy.device_keys_description,
    copy.guide.faq_encryption,
  ])
  await expect(icons).toHaveCount(3)
  await expect(
    caption
      .getByTestId('welcome-passwordless')
      .locator('#passwordless-login-hint'),
  ).toHaveText(copy.passwordless_description)
  await expect(welcome.locator('#passwordless-login-heading')).toHaveCount(1)
  await expect(welcome.locator('#passwordless-login-hint')).toHaveCount(1)
  for (const text of [copy.guide.hosted_sync, copy.guide.nook_sync]) {
    await expect(welcome.getByText(text, { exact: true })).toHaveCount(0)
  }
  const box = async (item: Locator) => {
    await expect(item).toBeVisible()
    return item.evaluate((el) => {
      const { left, right, top, bottom } = el.getBoundingClientRect()
      return { left, right, top, bottom }
    })
  }
  const firstIcon = await box(icons.first())
  const firstHeading = await box(headings.first())
  let bottom = firstHeading.top
  for (const index of [0, 1, 2]) {
    const icon = await box(icons.nth(index))
    const heading = await box(headings.nth(index))
    const description = await box(descriptions.nth(index))
    expect(icon.left).toBeCloseTo(firstIcon.left, 0)
    expect(icon.right).toBeLessThan(heading.left)
    expect(heading.left).toBe(firstHeading.left)
    expect(description.left).toBe(heading.left)
    expect(heading.top).toBeGreaterThanOrEqual(bottom)
    expect(description.top).toBeGreaterThanOrEqual(heading.bottom)
    bottom = description.bottom
  }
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
  const actions = welcome.getByTestId('setup-actions')
  expect(
    await actions.evaluate((el) => el.getBoundingClientRect().top),
  ).toBeGreaterThanOrEqual(end)
  const bottom = await heading.evaluate(
    (el) => el.getBoundingClientRect().bottom,
  )
  expect(
    await lead.evaluate((el) => el.getBoundingClientRect().top),
  ).toBeGreaterThanOrEqual(bottom)
}

export async function checkWelcomeTiles(
  welcome: Locator,
  copy: typeof enLocale.first_run,
) {
  const divider = welcome.getByTestId('welcome-divider')
  await expect(divider).toHaveText(copy.or)
  const fades = await divider.evaluate((el) =>
    ['::before', '::after'].map((pseudo) => {
      const style = getComputedStyle(el, pseudo)
      return (
        style.height === '1px' && style.backgroundImage.includes('gradient')
      )
    }),
  )
  expect(fades).toEqual([true, true])
  const tiles = welcome.getByTestId('welcome-tiles')
  await expect(tiles).toHaveCSS('border-width', '0px')
  const tile = async (name: string) => {
    const button = tiles.getByRole('button', { name, exact: true })
    await expect(button).not.toHaveAttribute('aria-haspopup', 'dialog')
    await expect(button).toHaveCSS('border-width', '0px')
    await expect(button.locator('svg')).toHaveCount(1)
    await expect(button.getByText(name, { exact: true })).toBeVisible()
    const box = (locator: Locator) =>
      locator.evaluate((el) => {
        const { top, left, bottom, right } = el.getBoundingClientRect()
        return { top, left, bottom, right }
      })
    const rect = await box(button)
    const icon = await box(button.locator('svg'))
    const label = await button
      .getByText(name, { exact: true })
      .evaluate((el) => {
        const range = document.createRange()
        range.selectNodeContents(el)
        const { top, left, bottom, right } = range.getBoundingClientRect()
        return { top, left, bottom, right }
      })
    expect((icon.right + icon.left) / 2).toBeCloseTo(
      (rect.left + rect.right) / 2,
      0,
    )
    expect(label.top).toBeGreaterThanOrEqual(icon.bottom)
    expect(label.left).toBeGreaterThanOrEqual(rect.left)
    expect(label.right).toBeLessThanOrEqual(rect.right)
    expect(label.bottom).toBeLessThanOrEqual(rect.bottom)
    return rect
  }
  const first = await tile(copy.open_vault)
  const second = await tile(copy.more_setup_options)
  expect(first.top).toBe(second.top)
  expect(first.bottom).toBe(second.bottom)
  expect(second.left - first.right).toBe(12)
}

export async function checkRussianDiagram(diagram: Locator) {
  const welcome = diagram.page().getByTestId('first-vault-start')
  await checkPasswordlessHeading(welcome, ruLocale.first_run)
  await diagram.page().setViewportSize({ width: 320, height: 640 })
  await checkWelcomePrinciples(welcome, ruLocale.first_run)
  await checkWelcomeTiles(welcome, ruLocale.first_run)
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
