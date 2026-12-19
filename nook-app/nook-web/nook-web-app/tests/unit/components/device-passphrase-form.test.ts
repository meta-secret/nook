import { fireEvent, render, waitFor } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import { NookVaultManager, NookDevicePassphraseSetup } from '$app-wasm'
import DevicePassphraseForm from '$lib/components/DevicePassphraseForm.svelte'
import {
  DevicePassphraseOperation,
  type DevicePassphraseRequest,
} from '$lib/vault/device-protection.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'
import { en } from '../../fixtures/locales'

afterEach(() => {
  vi.restoreAllMocks()
})

async function enroll() {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(en)
  vault.openManager(new NookVaultManager())
  VaultStateTestFixture.runStorageImmediately(vault)
  // The real single-use setup from WASM generates and checks the words.
  const free = vi.spyOn(NookDevicePassphraseSetup.prototype, 'free')
  const checkEntry = vi.spyOn(
    NookDevicePassphraseSetup.prototype,
    'check_entry',
  )
  const submitted: DevicePassphraseRequest[] = []
  const onSubmit = vi.fn(async (request: DevicePassphraseRequest) => {
    submitted.push(request)
  })
  const onCancel = vi.fn()
  const view = render(DevicePassphraseForm, {
    vault,
    operation: DevicePassphraseOperation.Enroll,
    initializeSession: true,
    welcome: true,
    onSubmit,
    onCancel,
  })
  const words = await view.findByTestId(
    'device-protection-device-passphrase-words',
  )
  const shown = words.textContent?.trim()
  if (!shown) throw new Error('Missing generated passphrase')
  return {
    view,
    words,
    onSubmit,
    onCancel,
    submitted,
    free,
    checkEntry,
    shown,
  }
}

/** The shown words with the first one swapped for another valid word. */
function mistyped(shown: string): string {
  const [first, ...rest] = shown.split('-')
  const replacement = ['abbey', 'abbot'].find((word) => word !== first)
  return [replacement, ...rest].join('-')
}

async function confirmStep(view: Awaited<ReturnType<typeof enroll>>['view']) {
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-continue'),
  )
  const input = view.getByTestId('device-protection-device-passphrase-input')
  if (!(input instanceof HTMLInputElement))
    throw new Error('Expected the passphrase input')
  return input
}

test('reveals one hyphenated five-word passphrase and confirms it on a second step', async () => {
  const { view, words, shown } = await enroll()
  expect(
    view.getByRole('heading', {
      name: en.device_protection.device_passphrase_reveal_title,
    }),
  ).toBeTruthy()
  expect(view.getByTestId('setup-step-meter').getAttribute('aria-label')).toBe(
    'Step 1 of 2',
  )
  const meter = view.getByTestId('setup-step-meter')
  expect(meter.textContent?.trim()).toBe('')
  expect(meter.querySelectorAll('.milestone')).toHaveLength(2)
  expect(meter.querySelectorAll('.active')).toHaveLength(1)
  expect(meter.querySelectorAll('.done')).toHaveLength(0)
  expect(words.childElementCount).toBe(0)
  expect(words.getAttribute('translate')).toBe('no')
  expect(words.getAttribute('dir')).toBe('ltr')
  expect(/^[^-\s]+(?:-[^-\s]+){4}$/.test(shown)).toBe(true)
  expect(words.closest('[role=group]')?.querySelector('button')).toBeFalsy()
  expect(
    view
      .getByTestId('device-protection-device-passphrase-continue')
      .textContent?.trim(),
  ).toBe(en.device_protection.device_passphrase_written)
  const input = await confirmStep(view)
  expect(
    view.getByRole('heading', {
      name: en.device_protection.device_passphrase_confirm_title,
    }),
  ).toBeTruthy()
  expect(view.getByTestId('setup-step-meter').getAttribute('aria-label')).toBe(
    'Step 2 of 2',
  )
  expect(meter.querySelectorAll('.done')).toHaveLength(1)
  expect(meter.querySelector('.milestone:last-child.active')).toBeTruthy()
  expect(
    view.getByLabelText(en.device_protection.device_passphrase_confirm_input),
  ).toBe(input)
  expect(
    view
      .getByTestId('device-protection-device-passphrase-confirm')
      .textContent?.trim(),
  ).toBe(en.device_protection.device_passphrase_turn_on)
  expect(
    view.queryByTestId('device-protection-device-passphrase-words'),
  ).toBeFalsy()
})

test('a mistyped entry keeps the setup, says so inline and keeps focus in the field', async () => {
  const { view, onSubmit, free, checkEntry, shown } = await enroll()
  const input = await confirmStep(view)
  const wrong = mistyped(shown)
  input.value = wrong
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-confirm'),
  )

  const mismatch = await view.findByTestId(
    'device-protection-device-passphrase-mismatch',
  )
  expect(mismatch.textContent?.trim()).toBe(
    en.device_protection.device_passphrase_mismatch,
  )
  expect(mismatch.getAttribute('role')).toBe('alert')
  expect(checkEntry).toHaveBeenCalledExactlyOnceWith(wrong)
  expect(onSubmit).not.toHaveBeenCalled()
  expect(free).not.toHaveBeenCalled()
  expect(input.value).toBe('')
  expect(input.getAttribute('aria-invalid')).toBe('true')
  await waitFor(() => expect(document.activeElement).toBe(input))

  input.value = shown.replaceAll('-', ' ')
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-confirm'),
  )
  await waitFor(() => expect(onSubmit).toHaveBeenCalledOnce())
})

test('Show the words again returns the same words from the same setup', async () => {
  const { view, free, onSubmit, submitted, checkEntry, shown } = await enroll()
  const input = await confirmStep(view)
  input.value = mistyped(shown)
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-confirm'),
  )
  await view.findByTestId('device-protection-device-passphrase-mismatch')

  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-show-again'),
  )
  const again = view.getByTestId('device-protection-device-passphrase-words')
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByRole('heading', {
        name: en.device_protection.device_passphrase_reveal_title,
      }),
    ),
  )
  expect(again.textContent?.trim() === shown).toBe(true)
  expect(free).not.toHaveBeenCalled()

  const retyped = await confirmStep(view)
  expect(retyped.value).toBe('')
  expect(
    view.queryByTestId('device-protection-device-passphrase-mismatch'),
  ).toBeFalsy()
  expect(await fireEvent.paste(retyped)).toBe(true)
  await fireEvent.input(retyped, { target: { value: shown } })
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-confirm'),
  )
  await waitFor(() => expect(onSubmit).toHaveBeenCalledOnce())
  expect(submitted[0]?.operation).toBe(DevicePassphraseOperation.Enroll)
  if (submitted[0]?.operation !== DevicePassphraseOperation.Enroll)
    throw new Error('enroll')
  // Both checks ran on the one setup that was finally submitted.
  expect(checkEntry).toHaveBeenCalledTimes(2)
  expect(new Set(checkEntry.mock.contexts)).toEqual(
    new Set([submitted[0].setup]),
  )
  expect(submitted[0].pin === shown).toBe(true)
})

test('Back from confirming shows the words; Back from the words frees the setup and leaves', async () => {
  const { view, free, onCancel } = await enroll()
  await confirmStep(view)
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-back'),
  )
  expect(
    view.getByTestId('device-protection-device-passphrase-words'),
  ).toBeTruthy()
  expect(free).not.toHaveBeenCalled()
  expect(onCancel).not.toHaveBeenCalled()

  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-cancel'),
  )
  expect(free).toHaveBeenCalledOnce()
  expect(onCancel).toHaveBeenCalledOnce()
})

test('empty confirmation explains what is required without checking the setup', async () => {
  const { view, onSubmit, checkEntry } = await enroll()
  const input = await confirmStep(view)
  await fireEvent.click(
    view.getByTestId('device-protection-device-passphrase-confirm'),
  )
  const error = await view.findByTestId(
    'device-protection-device-passphrase-required',
  )
  expect(error.textContent?.trim()).toBe(
    en.device_protection.device_passphrase_required,
  )
  expect(input.getAttribute('aria-describedby')).toBe(error.id)
  expect(document.activeElement).toBe(input)
  expect(checkEntry).not.toHaveBeenCalled()
  expect(onSubmit).not.toHaveBeenCalled()
  await fireEvent.input(input, { target: { value: 'x' } })
  expect(input.getAttribute('aria-invalid')).toBe('false')
})
