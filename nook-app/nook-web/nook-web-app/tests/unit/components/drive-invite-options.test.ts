import { fireEvent, render } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { afterEach, expect, test, vi } from 'vitest'
import type { GoogleDriveProvider } from '$lib/auth/providers'
import { googleOAuthSession } from '$lib/auth/google/oauth'
import DriveInviteOptions from '$lib/components/onboard-device/DriveInviteOptions.svelte'
import { DriveInviteMode } from '$lib/components/onboard-device/invite-row-state'
import { authorizedAccountsClient } from '$lib/vault/authorized-accounts'
import { en, ru } from '../../fixtures/locales'
import {
  ProviderFixtureCredentials,
  ProviderRowFixture,
} from '../provider-fixtures'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

type Options = ComponentProps<typeof DriveInviteOptions>
type Mount = { id: string; provider: GoogleDriveProvider }

function mount(id: string): Mount {
  const row = ProviderRowFixture.googleDrive(ProviderRowFixture.unscoped(id))
  if (
    row.provider.type !== 'oauth-file' ||
    row.provider.preset !== 'google-drive'
  )
    throw new Error('Expected a Drive fixture')
  return { id, provider: row.provider }
}

function show(locale: typeof en) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  const issueDrive = vi.fn<(id: string) => Promise<void>>(() =>
    Promise.resolve(),
  )
  const chooseLink = vi.fn<(choice: DriveInviteMode) => void>()
  const props = {
    vault,
    driveMounts: [mount('personal')],
    disabled: false,
    isGenerating: false,
    localError: '',
    issueDrive,
    chooseLink,
  } satisfies Options
  return { view: render(DriveInviteOptions, props), props }
}

afterEach(() => vi.restoreAllMocks())

test.each([en, ru])(
  'the private action explains replacement before issuing without looking up permissions',
  async (locale) => {
    const access = vi.spyOn(googleOAuthSession, 'ensureFreshDriveAccess')
    const list = vi.spyOn(authorizedAccountsClient, 'list')
    const grant = vi.spyOn(authorizedAccountsClient, 'add')
    const { view, props } = show(locale)
    const copy = locale.add_device
    const primary = view.getByRole('button', {
      name: copy.my_device,
      description: (text) =>
        text.includes(copy.drive_replacement) &&
        text.includes(ProviderFixtureCredentials.ACCOUNT),
    })
    expect(view.getByText(copy.drive_badge)).toBeTruthy()
    const account = view.getByText(ProviderFixtureCredentials.ACCOUNT)
    const summary = view.getByText(copy.drive_limit).closest('summary')
    if (!summary) throw new Error('Missing invitation limit disclosure')
    const disclosure = summary.closest('details')
    expect(disclosure?.open).toBe(false)
    // Chromium omits content inside closed details from the primary action's description.
    const description = primary
      .getAttribute('aria-describedby')
      ?.split(' ')
      .map((id) => document.getElementById(id))
    const warning = description?.find(
      (node) => node?.textContent?.trim() === copy.drive_replacement,
    )
    expect(warning?.isConnected).toBe(true)
    expect(warning?.closest('details')).toBeFalsy()
    expect(
      account.compareDocumentPosition(primary) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
    for (const action of [
      primary,
      view.getByRole('button', { name: copy.share_person }),
      view.getByRole('button', { name: copy.other_ways }),
    ]) {
      expect(
        action.compareDocumentPosition(summary) &
          Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy()
    }
    summary.focus()
    await fireEvent.click(summary)
    expect(document.activeElement).toBe(summary)
    expect(disclosure?.open).toBe(true)
    expect(
      disclosure
        ?.querySelector('[aria-hidden="true"]:not(svg)')
        ?.textContent?.trim(),
    ).toBe(copy.drive_replacement)
    expect(warning?.isConnected).toBe(true)
    await fireEvent.click(summary)
    expect(disclosure?.open).toBe(false)
    expect(document.activeElement).toBe(summary)
    expect(props.issueDrive).not.toHaveBeenCalled()
    expect(props.chooseLink).not.toHaveBeenCalled()
    expect(access).not.toHaveBeenCalled()
    expect(list).not.toHaveBeenCalled()
    expect(grant).not.toHaveBeenCalled()
    primary.focus()
    expect(document.activeElement).toBe(primary)
    await fireEvent.click(primary)
    expect(props.issueDrive).toHaveBeenCalledExactlyOnceWith('personal')
  },
)

test.each([en, ru])(
  'multiple Drive accounts describe only the selected account before issuing',
  async (locale) => {
    const { view, props } = show(locale)
    const work = mount('work')
    const email = 'work@example.test'
    work.provider.account = { state: 'email', email }
    await view.rerender({ ...props, driveMounts: [...props.driveMounts, work] })
    const primary = view.getByRole('button', {
      name: locale.add_device.my_device,
      description: locale.add_device.drive_replacement,
    })
    expect(primary.matches(':disabled')).toBe(true)
    for (const account of [ProviderFixtureCredentials.ACCOUNT, email]) {
      const choice = view.getByRole('radio', { name: account })
      choice.focus()
      await fireEvent.click(choice)
      expect(document.activeElement).toBe(choice)
      expect(
        view.getByRole('button', {
          name: locale.add_device.my_device,
          description: account + ' ' + locale.add_device.drive_replacement,
        }),
      ).toBe(primary)
    }
    expect(primary.matches(':disabled')).toBe(false)
    expect(props.issueDrive).not.toHaveBeenCalled()
    await fireEvent.click(primary)
    expect(props.issueDrive).toHaveBeenCalledExactlyOnceWith('work')
  },
)

test('sharing and manual connection remain separate user choices', async () => {
  const { view, props } = show(en)
  await fireEvent.click(
    view.getByRole('button', { name: en.add_device.share_person }),
  )
  expect(props.chooseLink).toHaveBeenCalledExactlyOnceWith(
    DriveInviteMode.Share,
  )
  await fireEvent.click(
    view.getByRole('button', { name: en.add_device.other_ways }),
  )
  expect(props.chooseLink).toHaveBeenLastCalledWith(DriveInviteMode.Manual)
  expect(props.issueDrive).not.toHaveBeenCalled()
})
