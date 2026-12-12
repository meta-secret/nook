import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { ok } from 'neverthrow'
import type { ComponentProps } from 'svelte'
import { expect, test, vi } from 'vitest'
import { supported_app_locales } from '$app-wasm'
import { ChoiceChips } from '$lib/components/ui/choice-chips'
import HeaderLanguageSelect from '$lib/components/HeaderLanguageSelect.svelte'
import BrowserSettingsPanel from '$lib/components/settings/BrowserSettingsPanel.svelte'
import { LocaleUpdateOutcome } from '$lib/vault/locale'
import { en } from '../../fixtures/locales'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

const down: KeyboardEventInit = { key: 'ArrowDown' }
const escape: KeyboardEventInit = { key: 'Escape' }

test('header keeps the language list open on failure and restores focus on Escape or success', async () => {
  const onselect = vi
    .fn<ComponentProps<typeof HeaderLanguageSelect>['onselect']>()
    .mockResolvedValueOnce(false)
    .mockResolvedValueOnce(true)
  const props: ComponentProps<typeof HeaderLanguageSelect> = {
    locale: 'en',
    label: en.settings.select_language,
    onselect,
  }
  const view = render(HeaderLanguageSelect, props)
  const trigger = view.getByRole('button')
  trigger.focus()
  await fireEvent.keyDown(trigger, down)
  const english = view.getByTestId('header-language-option-en')
  const russian = view.getByTestId('header-language-option-ru')
  await waitFor(() => expect(document.activeElement).toBe(english))
  await fireEvent.keyDown(english, down)
  expect(document.activeElement).toBe(russian)
  await fireEvent.click(russian)
  expect(onselect).toHaveBeenCalledWith('ru')
  expect(trigger.getAttribute('aria-expanded')).toBe('true')
  await fireEvent.keyDown(russian, escape)
  expect(document.activeElement).toBe(trigger)
  expect(trigger.getAttribute('aria-expanded')).toBe('false')

  await fireEvent.click(trigger)
  await fireEvent.click(view.getByTestId('header-language-option-ru'))
  await waitFor(() => expect(document.activeElement).toBe(trigger))
  expect(trigger.getAttribute('aria-expanded')).toBe('false')
  expect(onselect).toHaveBeenCalledTimes(2)
})

test('settings moves focus and the single tab stop across language choices', async () => {
  const vault = VaultStateTestFixture.create()
  vault.locale = 'en'
  vault.translations = JSON.stringify(en)
  const update = vi
    .spyOn(vault, 'updateLocale')
    .mockImplementation((request) => {
      vault.locale = request.newLocale
      return Promise.resolve(ok(LocaleUpdateOutcome.Updated))
    })
  const props: ComponentProps<typeof BrowserSettingsPanel> = { vault }
  const view = render(BrowserSettingsPanel, props)
  const english = view.getByTestId('language-choice-en')
  const russian = view.getByTestId('language-choice-ru')
  english.focus()
  await fireEvent.keyDown(english, escape)
  expect(update).not.toHaveBeenCalled()
  expect(document.activeElement).toBe(english)
  await fireEvent.keyDown(english, down)
  expect(document.activeElement).toBe(russian)
  expect(russian.getAttribute('aria-checked')).toBe('true')
  expect(russian.tabIndex).toBe(0)
  expect(english.tabIndex).toBe(-1)
  await fireEvent.keyDown(russian, down)
  expect(document.activeElement).toBe(english)
  expect(english.getAttribute('aria-checked')).toBe('true')
  expect(english.tabIndex).toBe(0)
  expect(russian.tabIndex).toBe(-1)
  expect(update).toHaveBeenCalledTimes(2)
})

test('disabled choices leave arrow keys to the surrounding page', async () => {
  const onpick = vi.fn<(value: string) => void>()
  const props: ComponentProps<typeof ChoiceChips> = {
    label: en.settings.language,
    choices: supported_app_locales(),
    value: 'en',
    disabled: true,
    testid: 'disabled-language',
    onpick,
  }
  const view = render(ChoiceChips, props)
  const english = view.getByTestId('disabled-language-en')
  expect(english.hasAttribute('disabled')).toBe(true)
  expect(await fireEvent.keyDown(english, down)).toBe(true)
  expect(onpick).not.toHaveBeenCalled()
})
