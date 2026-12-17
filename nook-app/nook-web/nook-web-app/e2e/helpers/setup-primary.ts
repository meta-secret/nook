import { expect, type Locator } from '@playwright/test'

export async function checkSetupPrimary(button: Locator) {
  await expect(button).toHaveCSS('border-radius', '3px')
  await expect(button).toHaveCSS('font-size', '17px')
  await expect(button).toHaveCSS('font-weight', '700')
  await expect(button).toHaveCSS('border-top-width', '0px')
  await expect(button).toHaveCSS('outline-style', 'none')
}

export async function checkSetupIcon(button: Locator) {
  const icon = button.locator('svg')
  await expect(icon).toHaveCSS('width', '22px')
  await expect(icon).toHaveCSS('height', '22px')
  await expect(icon).toHaveCSS('stroke-width', '2.5px')
}

export async function checkSetupFocus(button: Locator) {
  await expect(button).toBeFocused()
  await expect(button).toHaveCSS('outline-style', 'none')
  // One bottom stripe, with no outer ring or second shadow.
  await expect(button).toHaveCSS(
    'box-shadow',
    /^[a-z]+\([^)]+\) 0px -5px 0px 0px inset$/,
  )
}
