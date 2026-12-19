import { expect, type Locator, type Page } from '@playwright/test'
import { en as enLocale } from '../../tests/fixtures/locales'

export async function checkMobileChoicePage(surface: Locator) {
  const page = surface.page()
  await expect(surface).toBeVisible()
  await expect(
    page.locator(
      'dialog[open], [role="dialog"]:visible, [aria-modal="true"]:visible',
    ),
  ).toHaveCount(0)
  await expect(page.getByTestId('mobile-tab-bar')).toBeHidden()
  await expect(page.getByTestId('mobile-header')).toBeHidden()
  await expect(page.getByTestId('vault-panel')).toBeHidden()
  await expect(page.getByTestId('mobile-returning-unlock')).toBeHidden()
  const back = surface.getByTestId('mobile-page-back')
  await expect(back).toHaveAccessibleName(enLocale.common.back)
  await expect(back).toBeInViewport({ ratio: 1 })
  await expect(back).toHaveCSS('border-top-style', 'dotted')
  await expect(back.locator('svg')).toBeVisible()
  await expect(surface.getByRole('heading', { level: 1 })).toBeInViewport({
    ratio: 1,
  })
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    ),
  ).toBeLessThanOrEqual(0)
  return back
}

export async function checkLockedVaultOptions(page: Page) {
  const locked = page.getByTestId('mobile-returning-vault')
  const unlock = locked.getByTestId('mobile-returning-unlock')
  await expect(unlock).toBeInViewport({ ratio: 1 })
  await expect(unlock).toHaveAccessibleName(enLocale.workspace.unlock)
  await expect(locked.getByRole('button')).toHaveCount(1)
  await expect(page.getByTestId('mobile-returning-switch')).toHaveCount(0)
  const tools = page.getByTestId('header-mobile-tools-btn')
  const menu = page.getByTestId('header-mobile-tools')
  await expect(tools).toBeInViewport({ ratio: 1 })
  await tools.click()
  const back = await checkMobileChoicePage(menu)
  await expect(menu.getByTestId('mobile-returning-vault-option')).toHaveCount(0)
  await expect(menu.getByTestId('mobile-returning-manage-all')).toHaveCount(0)
  const recover = menu.getByTestId('mobile-keyring-join')
  await expect(recover).toBeInViewport({ ratio: 1 })
  await expect(recover).toHaveAccessibleName(
    enLocale.workspace.returning_recover,
  )
  const create = menu.getByTestId('mobile-keyring-create')
  await expect(create).toBeHidden()
  const advanced = menu.getByTestId('mobile-returning-separate')
  await expect(advanced).toHaveText(enLocale.workspace.mobile_advanced_options)
  await advanced.click()
  await expect(create).toHaveAccessibleName(
    enLocale.workspace.mobile_create_keys,
  )
  await back.click()
  await expect(tools).toBeFocused()
  await expect(unlock).toBeEnabled()
  await tools.press('Enter')
  await expect(menu).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(menu).toBeHidden()
  await expect(tools).toBeFocused()
}

export async function checkLockedVaultPicker(page: Page) {
  const trigger = page.getByTestId('mobile-returning-switch')
  const picker = page.getByTestId('mobile-returning-sheet')
  await expect(trigger).toHaveAccessibleName(enLocale.common.switch_vault)
  await expect(trigger).not.toHaveAttribute('aria-haspopup', 'dialog')
  await trigger.click()
  const back = await checkMobileChoicePage(picker)
  await expect(picker.getByRole('heading', { level: 1 })).toBeFocused()
  const choices = picker.getByTestId('mobile-returning-vault-option')
  await expect(choices).toHaveCount(2)
  // Back and one choice per vault. Recovery and separate keys stay in the header.
  await expect(picker.getByRole('button')).toHaveCount(3)
  await expect(picker.getByTestId('mobile-returning-separate')).toHaveCount(0)
  await back.click()
  await expect(trigger).toBeFocused()
  await trigger.press('Enter')
  await expect(picker).toBeVisible()
  const tools = page.getByTestId('header-mobile-tools-btn')
  await tools.click()
  await expect(page.getByTestId('header-mobile-tools')).toBeVisible()
  await expect(picker).toBeHidden()
  await page.keyboard.press('Escape')
  await expect(tools).toBeFocused()
  await expect(picker).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(picker).toBeHidden()
  await expect(trigger).toBeFocused()
  await trigger.click()
  return choices
}

export async function checkOpenVaultOptions(page: Page) {
  const switcher = page.getByTestId('mobile-keyring-switcher')
  const name = switcher.getByTestId('mobile-vault-name')
  await expect(name).toBeVisible()
  const label = (await name.innerText()).trim()
  expect(label).not.toBe('')
  await expect(switcher).toHaveAccessibleName(
    label + ' · ' + enLocale.settings.more_options,
  )
  await switcher.click()
  const options = page.getByTestId('mobile-keyrings-sheet')
  const back = await checkMobileChoicePage(options)
  await expect(page.getByTestId('authenticated-shell')).toHaveAttribute(
    'inert',
    '',
  )
  await expect(options.getByTestId('mobile-open-vault')).toHaveCount(0)
  await expect(options.getByRole('heading', { level: 1 })).toHaveText(
    enLocale.settings.more_options,
  )
  const create = options.getByTestId('mobile-switcher-new-vault')
  await expect(create).toBeEnabled()
  await expect(create).toHaveAccessibleName(enLocale.workspace.new_vault)
  const separate = options.getByTestId('mobile-separate-keys')
  await expect(options.getByTestId('mobile-keyring-create')).toBeHidden()
  await separate.click()
  await expect(options.getByTestId('mobile-keyring-create')).toBeEnabled()
  await expect(options.getByTestId('mobile-keyring-join')).toBeEnabled()
  await back.click()
  await expect(switcher).toBeFocused()
  await switcher.click()
  await create.click()
  const form = page.getByTestId('mobile-new-vault-sheet')
  const formBack = await checkMobileChoicePage(form)
  await expect(form.getByTestId('login-vault-name-input')).toBeEditable()
  await expect(options).toBeHidden()
  await formBack.click()
  await expect(create).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(switcher).toBeFocused()
  await expect(options).toBeHidden()
  await expect(page.getByTestId('vault-panel')).toBeVisible()
  await expect(name).toHaveText(label)
}
