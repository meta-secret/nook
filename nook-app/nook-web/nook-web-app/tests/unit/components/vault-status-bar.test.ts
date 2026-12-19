import { VaultStatusBarVariant } from '$lib/components/vault-status-bar-state'
import { cleanup, render } from '@testing-library/svelte'
import { tick, type ComponentProps } from 'svelte'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { NookVaultLastSync } from '$app-wasm'
import VaultStatusBar from '$lib/components/VaultStatusBar.svelte'
import { en, ru } from '../../fixtures/locales'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.restoreAllMocks()
})

test.each([en, ru])(
  'updates the localized age only at its next display boundary',
  async (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    const savedAt = Date.now() - 250
    using lastSync = NookVaultLastSync.synced(savedAt)
    const props: ComponentProps<typeof VaultStatusBar> = { vault, lastSync }
    const view = render(VaultStatusBar, props)
    const label = view.getByTestId('vault-last-sync')
    const messages = locale.status_bar
    expect(label.textContent).toContain(messages.just_now)
    await vi.advanceTimersToNextTimerAsync()
    expect(Date.now() - savedAt).toBe(5000)
    expect(label.textContent).toContain(
      messages.secs_ago.replace('{secs}', '5'),
    )
    await vi.advanceTimersByTimeAsync(55000)
    expect(label.textContent).toContain(
      messages.mins_ago.replace('{mins}', '1'),
    )
    await vi.advanceTimersToNextTimerAsync()
    expect(Date.now() - savedAt).toBe(120000)
    await vi.advanceTimersByTimeAsync(3480000)
    expect(label.textContent).toContain(
      messages.hours_ago.replace('{hours}', '1'),
    )
    await vi.advanceTimersToNextTimerAsync()
    expect(Date.now() - savedAt).toBe(7200000)
    view.unmount()
    expect(vi.getTimerCount()).toBe(0)
  },
)

test('drops the pending update in a hidden tab and refreshes immediately on return', async () => {
  const visibility = vi
    .spyOn(document, 'visibilityState', 'get')
    .mockReturnValue('visible')
  using lastSync = NookVaultLastSync.synced(Date.now())
  const props: ComponentProps<typeof VaultStatusBar> = { lastSync }
  const view = render(VaultStatusBar, props)
  const label = view.getByTestId('vault-last-sync')
  visibility.mockReturnValue('hidden')
  document.dispatchEvent(new Event('visibilitychange'))
  await tick()
  expect(vi.getTimerCount()).toBe(0)
  await vi.advanceTimersByTimeAsync(90000)
  expect(label.textContent).toContain(en.status_bar.just_now)
  visibility.mockReturnValue('visible')
  document.dispatchEvent(new Event('visibilitychange'))
  await tick()
  expect(label.textContent).toContain(
    en.status_bar.mins_ago.replace('{mins}', '1'),
  )
  expect(vi.getTimerCount()).toBe(1)
  view.unmount()
})

test('skips absent or concealed sync ages and replaces a prior deadline on sync', async () => {
  using never = NookVaultLastSync.never_synced()
  using older = NookVaultLastSync.synced(Date.now() - 59000)
  using latest = NookVaultLastSync.synced(Date.now())
  type Props = ComponentProps<typeof VaultStatusBar>
  const initial: Props = { lastSync: never }
  const concealed: Props = { lastSync: older, showSyncStatus: false }
  const shown: Props = { lastSync: older, showSyncStatus: true }
  const refreshed: Props = { lastSync: latest, showSyncStatus: true }
  const view = render(VaultStatusBar, initial)
  expect(vi.getTimerCount()).toBe(0)
  await view.rerender(shown)
  expect(vi.getTimerCount()).toBe(1)
  await view.rerender(refreshed)
  const before = Date.now()
  await vi.advanceTimersToNextTimerAsync()
  expect(Date.now() - before).toBe(5000)
  await view.rerender(concealed)
  expect(vi.getTimerCount()).toBe(0)
  view.unmount()
})

test('a clock rollback cannot schedule a timer beyond the browser limit', async () => {
  using lastSync = NookVaultLastSync.synced(Date.now() + 3_000_000_000)
  const props: ComponentProps<typeof VaultStatusBar> = { lastSync }
  const before = Date.now()
  const view = render(VaultStatusBar, props)
  await vi.advanceTimersToNextTimerAsync()
  expect(Date.now() - before).toBe(5000)
  expect(view.getByTestId('vault-last-sync').textContent).toContain(
    en.status_bar.just_now,
  )
  view.unmount()
})

test('mobile notices leave no status row or timer after dismissal', async () => {
  using lastSync = NookVaultLastSync.synced(Date.now())
  const props: ComponentProps<typeof VaultStatusBar> = {
    lastSync,
    variant: VaultStatusBarVariant.Toast,
    showSyncStatus: false,
    onDismissSuccess: vi.fn(),
    successMsg: en.status_bar.just_now,
  }
  const view = render(VaultStatusBar, props)
  expect(view.getByTestId('app-success').textContent).toContain(
    en.status_bar.just_now,
  )
  expect(view.queryByTestId('vault-last-sync')).toBeFalsy()
  view.getByTestId('dismiss-success-btn').click()
  expect(props.onDismissSuccess).toHaveBeenCalledOnce()
  await vi.advanceTimersByTimeAsync(0)
  const cleared: ComponentProps<typeof VaultStatusBar> = {
    ...props,
    successMsg: '',
  }
  await view.rerender(cleared)
  expect(view.queryByTestId('mobile-toast')).toBeFalsy()
  expect(vi.getTimerCount()).toBe(0)
})
