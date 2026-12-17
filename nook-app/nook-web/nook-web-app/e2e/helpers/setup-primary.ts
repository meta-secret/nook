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

export async function checkSetupFocus(button: Locator) {
  await expect(button).toBeFocused()
  await expect(button).toHaveCSS('outline-style', 'none')
  await expect(button).toHaveCSS('box-shadow', 'none')
  await expect(button).toHaveCSS('text-decoration-line', 'underline')
  await expect(button).toHaveCSS('text-decoration-thickness', '3px')
  await expect(button).toHaveCSS('text-underline-offset', '4px')
}
