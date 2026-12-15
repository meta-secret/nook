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
    const summary = view.getByText(copy.drive_limit).closest('summary')
    if (!summary) throw new Error('Missing invitation limit disclosure')
    const disclosure = summary.closest('details')
    expect(disclosure?.open).toBe(false)
    await fireEvent.click(summary)
    expect(disclosure?.open).toBe(true)
    expect(disclosure?.textContent).toContain(copy.drive_replacement)
    expect(props.issueDrive).not.toHaveBeenCalled()
    expect(props.chooseLink).not.toHaveBeenCalled()
    expect(access).not.toHaveBeenCalled()
    expect(list).not.toHaveBeenCalled()
    expect(grant).not.toHaveBeenCalled()
    await fireEvent.click(primary)
    expect(props.issueDrive).toHaveBeenCalledExactlyOnceWith('personal')
  },
)

test('multiple Drive accounts require a choice before issuing from one primary action', async () => {
  const { view, props } = show(en)
  const work = mount('work')
  const email = 'work@example.test'
  work.provider.account = { state: 'email', email }
  await view.rerender({ ...props, driveMounts: [...props.driveMounts, work] })
  const primary = view.getByRole('button', { name: en.add_device.my_device })
  expect(primary.matches(':disabled')).toBe(true)
  await fireEvent.click(view.getByRole('radio', { name: email }))
  expect(primary.matches(':disabled')).toBe(false)
  expect(props.issueDrive).not.toHaveBeenCalled()
  await fireEvent.click(primary)
  expect(props.issueDrive).toHaveBeenCalledExactlyOnceWith('work')
})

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
