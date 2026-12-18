import { expect, type Locator } from '@playwright/test'

export async function checkSetupPrimary(button: Locator) {
  await expect(button).toHaveCSS('border-radius', '4px')
  await expect(button).toHaveCSS('font-size', '17px')
  await expect(button).toHaveCSS('font-weight', '700')
  await expect(button).toHaveCSS('border-top-width', '0px')
  await expect(button).toHaveCSS('outline-style', 'none')
  await expect(button).toHaveCSS('box-shadow', 'none')
  await expect(button).toHaveCSS('background-image', 'none')
}

export async function checkSetupIcon(button: Locator) {
  const icon = button.locator('svg')
  await expect(icon).toHaveCSS('width', '22px')
  await expect(icon).toHaveCSS('height', '22px')
  await expect(icon).toHaveCSS('stroke-width', '2.5px')
}

/** Keyboard focus draws the theme ring around the action, offset from it. */
export async function checkSetupFocus(button: Locator) {
  await expect(button).toBeFocused()
  // Resolve the theme token in the browser's color space.
  const ring = await button.evaluate((element) => {
    const sample = document.createElement('span')
    sample.hidden = true
    sample.style.color = 'var(--ring)'
    element.append(sample)
    try {
      return getComputedStyle(sample).color
    } finally {
      sample.remove()
    }
  })
  await expect(button).toHaveCSS('outline-style', 'solid')
  await expect(button).toHaveCSS('outline-width', '2px')
  await expect(button).toHaveCSS('outline-offset', '3px')
  await expect(button).toHaveCSS('outline-color', ring)
  await expect(button).toHaveCSS('box-shadow', 'none')
  await expect(button).toHaveCSS('text-decoration-line', 'none')
}
