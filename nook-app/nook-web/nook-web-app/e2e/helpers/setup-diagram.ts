import { DiagramLocation } from '../../tests/fixtures/diagram-location'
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

const box = async (item: Locator) => {
  await expect(item).toBeVisible()
  return item.evaluate((el) => {
    const { left, right, top, bottom } = el.getBoundingClientRect()
    return { left, right, top, bottom }
  })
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

export async function checkWelcomeActionBar(
  welcome: Locator,
  copy: typeof enLocale.first_run,
) {
  const bar = welcome.getByTestId('welcome-action-bar')
  const primary = await box(welcome.getByTestId('device-protection-setup-btn'))
  const frame = await box(bar)
  const gap = frame.top - primary.bottom
  expect(gap).toBeGreaterThanOrEqual(10)
  expect(gap).toBeLessThanOrEqual(12)
  await expect(bar).toHaveCSS('border-width', '0px')
  await expect(bar).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
  const divider = await box(bar.locator(':scope > span[aria-hidden="true"]'))
  expect(divider.right - divider.left).toBe(1)
  expect(divider.bottom - divider.top).toBe(20)
  expect((divider.bottom + divider.top) / 2).toBeCloseTo(
    (frame.top + frame.bottom) / 2,
    0,
  )
  const action = async (name: string) => {
    const button = bar.getByRole('button', { name, exact: true })
    await expect(button).not.toHaveAttribute('aria-haspopup', 'dialog')
    await expect(button).toHaveCSS('border-width', '0px')
    await expect(button).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    const rect = await box(button)
    expect(rect.bottom - rect.top).toBeGreaterThanOrEqual(48)
    const icon = await box(button.locator('svg'))
    expect(icon.right - icon.left).toBeGreaterThanOrEqual(17)
    expect(icon.right - icon.left).toBeLessThanOrEqual(18)
    const text = button.getByText(name, { exact: true })
    await expect(text).toHaveCSS('font-weight', '500')
    const size = await text.evaluate((el) =>
      parseFloat(getComputedStyle(el).fontSize),
    )
    expect(size).toBeGreaterThanOrEqual(14)
    expect(size).toBeLessThanOrEqual(15)
    const label = await text.evaluate((el) => {
      const range = document.createRange()
      range.selectNodeContents(el)
      const { top, left, bottom, right } = range.getBoundingClientRect()
      return { top, left, bottom, right }
    })
    expect(icon.left).toBeGreaterThanOrEqual(rect.left)
    expect(icon.right).toBeLessThan(label.left)
    expect(icon.bottom).toBeGreaterThan(label.top)
    expect(icon.top).toBeLessThan(label.bottom)
    expect(label.top).toBeGreaterThanOrEqual(rect.top)
    expect(label.right).toBeLessThanOrEqual(rect.right)
    expect(label.bottom).toBeLessThanOrEqual(rect.bottom)
    return rect
  }
  const first = await action(copy.open_vault)
  const second = await action(copy.more_setup_options)
  expect(first.right).toBeLessThanOrEqual(divider.left)
  expect(second.left).toBeGreaterThanOrEqual(divider.right)
  expect(first.left).toBeGreaterThanOrEqual(frame.left)
  expect(second.right).toBeLessThanOrEqual(frame.right)
}

export async function checkRussianDiagram(diagram: Locator) {
  const welcome = diagram.page().getByTestId('first-vault-start')
  await checkPasswordlessHeading(welcome, ruLocale.first_run)
  await diagram.page().setViewportSize({ width: 320, height: 640 })
  await checkWelcomePrinciples(welcome, ruLocale.first_run)
  await checkWelcomeActionBar(welcome, ruLocale.first_run)
  await expect(diagram.getByTestId('welcome-how-it-works')).toHaveCount(0)
  await expect(diagram.getByTestId('welcome-explanation')).toHaveCount(0)
  await checkDiagramCaptions(diagram, ruLocale.first_run.guide)
}

export async function checkCurrentLocation(
  diagram: Locator,
  target: DiagramLocation,
) {
  const current = diagram.locator('.location[aria-current="step"]')
  await expect(current).toHaveCount(1)
  await expect(diagram.locator('.location.' + target)).toHaveAttribute(
    'aria-current',
    'step',
  )
  await expect(current.locator('.location-label')).toHaveCSS(
    'font-weight',
    '600',
  )
  const others = diagram.locator(
    '.location:not([aria-current]) .location-label',
  )
  await expect(others).toHaveCount(2)
  for (const other of await others.all()) {
    await expect(other).toBeVisible()
    await expect(other).toHaveCSS('font-weight', '400')
  }
}

export async function checkStaticDevices(
  diagram: Locator,
  guide: typeof enLocale.first_run.guide,
) {
  for (const side of ['source', 'destination']) {
    const device = diagram.locator('.location.' + side)
    await expect(device.getByRole('img')).toBeVisible()
    await expect(
      device.locator(
        'button, [role="button"], [tabindex], .location-label svg',
      ),
    ).toHaveCount(0)
    await device.locator('.location-label').click()
    await expect(
      diagram.getByRole('region', { name: guide.detail_device }),
    ).toHaveCount(0)
    await expect(
      diagram.getByRole('region', { name: guide.detail_others }),
    ).toHaveCount(0)
  }
}

export async function checkDiagramCaptions(
  diagram: Locator,
  guide: typeof enLocale.first_run.guide,
) {
  await checkStaticDevices(diagram, guide)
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
      const place = el.closest('.location')
      const places = el.closest('.locations')
      if (!place || !places) return false
      // A device caption stays in its column. The cloud caption may spread
      // under the links, never into the device captions beside it.
      const cloud = place.classList.contains('cloud')
      const column = place.getBoundingClientRect()
      const start = cloud
        ? places.querySelector('.source')?.getBoundingClientRect().right
        : column.left
      const end = cloud
        ? places.querySelector('.destination')?.getBoundingClientRect().left
        : column.right
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT)
      while (walker.nextNode()) {
        const node = walker.currentNode
        if (!(node instanceof Text)) return false
        for (const word of node.data.matchAll(/\S+/g)) {
          range.setStart(node, word.index)
          range.setEnd(node, word.index + word[0].length)
          if (range.getClientRects().length !== 1) return false
        }
      }
      return (
        start !== undefined &&
        end !== undefined &&
        text.left >= Math.max(0, start) &&
        text.right <= Math.min(window.innerWidth, end)
      )
    })
    expect(fits, caption).toBe(true)
  }
}
