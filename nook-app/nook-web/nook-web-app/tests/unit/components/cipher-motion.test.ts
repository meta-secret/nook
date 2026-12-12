import { cleanup, render } from '@testing-library/svelte'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { CipherField, CipherStrip } from '$lib/components/ui/cipher'

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

test('the cipher field and strip animate briefly then stay still without timers', async () => {
  const random = vi.spyOn(Math, 'random').mockReturnValue(0)
  const field = render(CipherField)
  const strip = render(CipherStrip)
  const initial = strip.container.textContent
  random.mockReturnValue(0.5)
  await vi.advanceTimersByTimeAsync(1000)
  expect(field.container.querySelector('.nk-cipher-hot')).toBeTruthy()
  expect(strip.container.textContent).not.toBe(initial)
  await vi.advanceTimersByTimeAsync(1000)
  expect(vi.getTimerCount()).toBe(0)
  const resting = document.body.textContent
  await vi.advanceTimersByTimeAsync(5000)
  expect(document.body.textContent).toBe(resting)
})

test('hiding the page ends the intro without replaying it on return', async () => {
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false)
  render(CipherField)
  render(CipherStrip)
  await vi.advanceTimersByTimeAsync(300)
  hidden.mockReturnValue(true)
  document.dispatchEvent(new Event('visibilitychange'))
  expect(vi.getTimerCount()).toBe(0)
  hidden.mockReturnValue(false)
  document.dispatchEvent(new Event('visibilitychange'))
  expect(vi.getTimerCount()).toBe(0)
})

test('hidden tabs and reduced motion render static ciphertext from the start', () => {
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
  render(CipherField)
  render(CipherStrip)
  expect(vi.getTimerCount()).toBe(0)
  hidden.mockReturnValue(false)
  const preference = window.matchMedia('(prefers-reduced-motion: reduce)')
  vi.spyOn(preference, 'matches', 'get').mockReturnValue(true)
  vi.spyOn(window, 'matchMedia').mockReturnValue(preference)
  render(CipherField)
  render(CipherStrip)
  expect(vi.getTimerCount()).toBe(0)
})

test('switching to reduced motion ends an active intro', () => {
  const preference = window.matchMedia('(prefers-reduced-motion: reduce)')
  const reduced = vi.spyOn(preference, 'matches', 'get').mockReturnValue(false)
  vi.spyOn(window, 'matchMedia').mockReturnValue(preference)
  render(CipherField)
  render(CipherStrip)
  expect(vi.getTimerCount()).toBeGreaterThan(0)
  reduced.mockReturnValue(true)
  preference.dispatchEvent(new Event('change'))
  expect(vi.getTimerCount()).toBe(0)
})

test('unmounting during the intro releases all timers', () => {
  const field = render(CipherField)
  const strip = render(CipherStrip)
  field.unmount()
  strip.unmount()
  expect(vi.getTimerCount()).toBe(0)
})
