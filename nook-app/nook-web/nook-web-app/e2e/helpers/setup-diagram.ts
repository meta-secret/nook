import { DiagramLocation } from '../../tests/fixtures/diagram-location'
import { expect, type Locator } from '@playwright/test'
import { en as enLocale, ru as ruLocale } from '../../tests/fixtures/locales'

export async function checkDiagramTitle(diagram: Locator, locale = enLocale) {
  const page = diagram.page()
  const row = page.locator('.welcome-title-row')
  const title = row.getByRole('heading', { level: 1 })
  // The page can show a generated passphrase. Locator matcher failures
  // attach the whole accessibility tree, so compare only nonsecret values.
  await expect
    .poll(async () => (await title.innerText()).trim())
    .toBe(locale.first_run.title)
  await expect
    .poll(() => page.getByText(locale.first_run.title, { exact: true }).count())
    .toBe(1)
  await expect
    .poll(() => title.evaluate((node) => getComputedStyle(node).textAlign))
    .toBe('center')
  const menu = row.getByTestId('keyring-more-options')
  const header = page.locator('.app-header:visible')
  const mobile = await page.evaluate(
    () => matchMedia('(width < 40rem)').matches,
  )
  await expect
    .poll(() => header.getByTestId('keyring-more-options').count())
    .toBe(0)
  if (mobile) {
    await expect.poll(() => menu.count()).toBe(0)
    await expect
      .poll(() => header.getByTestId('header-mobile-tools-btn').isVisible())
      .toBe(true)
    const logo = await box(header.getByTestId('nook-logo'))
    const wordmark = await box(header.getByText('Nook', { exact: true }))
    expect(logo.right).toBeLessThanOrEqual(wordmark.left)
    expect((logo.top + logo.bottom) / 2).toBeCloseTo(
      (wordmark.top + wordmark.bottom) / 2,
      0,
    )
    await expect
      .poll(() => header.evaluate((node) => getComputedStyle(node).height))
      .toBe('53px')
  } else {
    await expect.poll(() => menu.isVisible()).toBe(true)
    await expect
      .poll(() => page.getByTestId('header-mobile-tools-btn').isHidden())
      .toBe(true)
  }
  const label = await box(title)
  const art = await box(diagram)
  expect(label.bottom - label.top).toBeGreaterThan(16)
  expect(label.bottom).toBeLessThanOrEqual(art.top)
  expect((label.left + label.right) / 2).toBeCloseTo(
    (art.left + art.right) / 2,
    0,
  )
  if (!mobile) {
    const trigger = await box(menu)
    expect(trigger.right).toBeCloseTo(art.right, 0)
    expect(trigger.left).toBeGreaterThanOrEqual(label.right)
    expect(
      Math.abs(trigger.top + trigger.bottom - label.top - label.bottom),
    ).toBeLessThanOrEqual(2)
  }
}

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
  await expect.poll(() => item.isVisible()).toBe(true)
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
  await expect(welcome.getByTestId('welcome-how-it-works')).toHaveCount(0)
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
  const lead = guide.locator('#passwordless-login-hint')
  await expect(welcome.locator('#passwordless-login-heading')).toHaveCount(1)
  await expect(welcome.locator('#passwordless-login-hint')).toHaveCount(1)
  await expect(lead).toHaveText(copy.passwordless_description)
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
  locale: typeof enLocale,
) {
  const bar = welcome.getByTestId('welcome-action-bar')
  // Both controls move together when the phone dock settles after resize.
  // Sample them in one layout frame so motion cannot inflate their gap.
  const { frame, gap, divider } = await bar.evaluate((element) => {
    const primary = element
      .closest('form')
      ?.querySelector('[data-testid="device-protection-setup-btn"]')
    if (!primary) throw new Error('Missing primary welcome action')
    const separator = element.querySelector(':scope > span[aria-hidden="true"]')
    if (!separator) throw new Error('Missing welcome divider')
    const measure = (part: Element) => {
      const { top, bottom, left, right } = part.getBoundingClientRect()
      return { top, bottom, left, right }
    }
    const frame = measure(element)
    return {
      frame,
      divider: measure(separator),
      gap: frame.top - measure(primary).bottom,
    }
  })
  expect(gap).toBeGreaterThanOrEqual(10)
  expect(gap).toBeLessThanOrEqual(12)
  await expect(bar).toHaveCSS('border-width', '0px')
  await expect(bar).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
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
    const text = button.getByText(name, { exact: true })
    await expect(text).toHaveCSS('font-weight', '500')
    const size = await text.evaluate((el) =>
      parseFloat(getComputedStyle(el).fontSize),
    )
    expect(size).toBeGreaterThanOrEqual(14)
    expect(size).toBeLessThanOrEqual(15)
    const { rect, icon, label } = await text.evaluate((el) => {
      const button = el.closest('button')
      const svg = button?.querySelector('svg')
      if (!button || !svg) throw new Error('Missing welcome action or icon')
      const range = document.createRange()
      range.selectNodeContents(el)
      const measure = (part: Element | Range) => {
        const { top, left, bottom, right } = part.getBoundingClientRect()
        return { top, left, bottom, right }
      }
      return {
        rect: measure(button),
        icon: measure(svg),
        label: measure(range),
      }
    })
    expect(rect.bottom - rect.top).toBeGreaterThanOrEqual(48)
    expect(icon.right - icon.left).toBeGreaterThanOrEqual(17)
    expect(icon.right - icon.left).toBeLessThanOrEqual(18)
    expect(icon.left).toBeGreaterThanOrEqual(rect.left)
    expect(icon.right).toBeLessThan(label.left)
    expect(icon.bottom).toBeGreaterThan(label.top)
    expect(icon.top).toBeLessThan(label.bottom)
    expect(label.top).toBeGreaterThanOrEqual(rect.top)
    expect(label.right).toBeLessThanOrEqual(rect.right)
    expect(label.bottom).toBeLessThanOrEqual(rect.bottom)
    return rect
  }
  const first = await action(locale.first_run.open_vault)
  const second = await action(locale.device_protection.device_passphrase_choice)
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
  await checkWelcomeActionBar(welcome, ruLocale)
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

/** Whether a flush diagram's device captions must fit on one line. */
export enum DeviceCaptionLines {
  One = 'one',
  Wrapping = 'wrapping',
}

/** A static diagram spans its content column: each device block meets a
 * column edge with its art centred over its caption, and the cloud holds the
 * diagram's centreline. Each link runs from its device art to the cloud, so
 * the two links differ whenever the device blocks do. */
export async function checkFlushDiagram(
  diagram: Locator,
  column: { left: number; right: number },
  captions: DeviceCaptionLines,
) {
  const layout = await diagram.evaluate((frame) => {
    const locations = frame.querySelector('.locations')
    if (!locations) throw new Error('Missing diagram locations')
    const edges = (element: Element) => {
      const { left, right } = element.getBoundingClientRect()
      return { left, right }
    }
    const place = (side: string) => {
      const location = locations.querySelector('.location.' + side)
      const caption = location?.querySelector('.location-label')
      const art = location?.querySelector('.symbol > :first-child')
      if (!location || !caption || !art)
        throw new Error('Missing diagram ' + side)
      const range = document.createRange()
      range.selectNodeContents(caption)
      const lines = new Set(
        [...range.getClientRects()].map((line) => Math.round(line.top)),
      )
      return {
        block: edges(location),
        art: edges(art),
        caption: edges(caption),
        lines: lines.size,
      }
    }
    return {
      box: edges(locations),
      source: place('source'),
      cloud: place('cloud'),
      destination: place('destination'),
      links: [...locations.querySelectorAll('.connector')].map(
        (link) => link.getBoundingClientRect().width,
      ),
      overflow: [
        document.documentElement.scrollWidth - window.innerWidth,
        frame.scrollWidth - frame.clientWidth,
        locations.scrollWidth - locations.clientWidth,
      ],
    }
  })
  const middle = ({ left, right }: { left: number; right: number }) =>
    (left + right) / 2
  const { box, source, cloud, destination, links, overflow } = layout
  expect(overflow).toEqual([0, 0, 0])
  expect(Math.abs(box.left - column.left)).toBeLessThanOrEqual(1)
  expect(Math.abs(box.right - column.right)).toBeLessThanOrEqual(1)
  expect(Math.abs(source.block.left - box.left)).toBeLessThanOrEqual(1)
  expect(Math.abs(destination.block.right - box.right)).toBeLessThanOrEqual(1)
  expect(Math.abs(middle(cloud.art) - middle(box))).toBeLessThanOrEqual(0.5)
  for (const { art, caption } of [source, cloud, destination]) {
    expect(Math.abs(middle(art) - middle(caption))).toBeLessThanOrEqual(1)
    for (const part of [art, caption]) {
      expect(part.left).toBeGreaterThanOrEqual(box.left - 0.5)
      expect(part.right).toBeLessThanOrEqual(box.right + 0.5)
    }
  }
  expect(source.art.right).toBeLessThan(cloud.art.left)
  expect(cloud.art.right).toBeLessThan(destination.art.left)
  // Each tick is spaced 8px apart. Leave room for more than two intervals.
  expect(links).toHaveLength(2)
  for (const link of links) expect(link).toBeGreaterThan(16)
  if (captions === DeviceCaptionLines.One) {
    expect([source.lines, destination.lines]).toEqual([1, 1])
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
        typeof start === 'number' &&
        typeof end === 'number' &&
        text.left >= Math.max(0, start) &&
        text.right <= Math.min(window.innerWidth, end)
      )
    })
    expect(fits, caption).toBe(true)
  }
}

/** The outer drawings differ in width. Their centres mirror each other,
 * while each connector sits midway between the facing edges of its drawings. */
export async function checkDesktopSetup(panel: Locator, primary: Locator) {
  await expect(primary).toHaveCSS('outline-style', 'none')
  const page = panel.page()
  const original = page.viewportSize()
  if (!original) throw new Error('Missing setup viewport')
  const measure = (part: Locator) =>
    part.evaluate((element) => {
      const { left, right } = element.getBoundingClientRect()
      return { left, right, center: (left + right) / 2 }
    })
  const art = (side: string) =>
    measure(panel.locator('.locations .' + side + ' .symbol > :first-child'))
  const links = panel.locator('.locations .connector')
  for (const viewport of [
    { width: 758, height: 696 },
    { width: 1280, height: 800 },
  ]) {
    await page.setViewportSize(viewport)
    await expect(links).toHaveCount(2)
    await page.evaluate(async () => {
      await document.fonts.ready
    })
    const menu = panel.getByTestId('keyring-more-options')
    await expect(menu).toBeVisible()
    const heading = panel.getByRole('heading', { level: 1 })
    const text = await heading.evaluate((element) => {
      const range = document.createRange()
      range.selectNodeContents(element)
      const { left, right, top, bottom } = range.getBoundingClientRect()
      return { left, right, top, bottom }
    })
    const trigger = await menu.boundingBox()
    if (!trigger) throw new Error('Missing title menu')
    expect(
      Math.abs((text.left + text.right) / 2 - viewport.width / 2),
    ).toBeLessThanOrEqual(1)
    expect(text.right).toBeLessThan(trigger.x)
    expect(
      Math.abs((text.top + text.bottom) / 2 - (trigger.y + trigger.height / 2)),
    ).toBeLessThanOrEqual(4)
    const [box, title, action, device, cloud, others, first, second] =
      await Promise.all([
        measure(panel),
        measure(heading),
        measure(primary),
        art('source'),
        art('cloud'),
        art('destination'),
        measure(links.first()),
        measure(links.last()),
      ])
    expect(trigger.x + trigger.width).toBeCloseTo(box.right, 0)
    for (const part of [box, title, action, cloud]) {
      expect(Math.abs(part.center - viewport.width / 2)).toBeLessThanOrEqual(1)
    }
    expect(
      Math.abs((device.center + others.center) / 2 - cloud.center),
    ).toBeLessThanOrEqual(1)
    for (const [left, link, right] of [
      [device, first, cloud],
      [cloud, second, others],
    ] as const) {
      expect(link.left).toBeGreaterThan(left.right)
      expect(link.right).toBeLessThan(right.left)
      expect(
        Math.abs(link.center - (left.right + right.left) / 2),
      ).toBeLessThanOrEqual(1)
    }
  }
  await page.setViewportSize(original)
}
