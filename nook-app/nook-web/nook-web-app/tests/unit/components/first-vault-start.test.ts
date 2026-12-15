import { fireEvent, render, within } from '@testing-library/svelte'
import { expect, test, vi } from 'vitest'
import { en as enLocale, ru as ruLocale } from '../../fixtures/locales'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import FirstVaultStart from '$lib/components/login/FirstVaultStart.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

function welcome(locale: typeof enLocale) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  const onCreate = vi.fn()
  const onConnectStorage = vi.fn()
  const view = render(FirstVaultStart, {
    vault,
    isBusy: false,
    isVerifying: false,
    onCreate,
    onConnectStorage,
  })
  return { vault, view, onCreate, onConnectStorage }
}

test.each([enLocale, ruLocale])(
  'offers both vault paths before showing either branch’s progress',
  async (locale) => {
    const { vault, view, onCreate, onConnectStorage } = welcome(locale)
    const dock = within(view.getByTestId('setup-actions'))
    expect(dock.getAllByRole('button')).toEqual([
      dock.getByRole('button', {
        name: locale.first_run.create,
        description: locale.first_run.first_device_path,
      }),
      dock.getByRole('button', {
        name: locale.first_run.already_use_nook,
        description: locale.first_run.second_device_prompt,
      }),
    ])
    expect(view.queryAllByTestId('returning-vault-routes')).toHaveLength(0)
    expect(view.queryAllByTestId('login-access-check-link')).toHaveLength(0)
    const labels = locale.first_run.local_first
    const dataPath = view.getByRole('figure', {
      name: labels.diagram_description,
    })
    const guide = locale.first_run.guide
    const diagram = within(dataPath)
    expect(
      diagram.getByRole('heading', { name: locale.first_run.title, level: 1 }),
    ).toBeTruthy()
    expect(diagram.getByText(labels.optional_sync)).toBeTruthy()
    expect(
      diagram.getByRole('img', { name: guide.encrypted_copy }),
    ).toBeTruthy()
    expect(diagram.getByRole('img', { name: guide.device_series })).toBeTruthy()
    expect(diagram.getAllByRole('img')).toHaveLength(2)
    expect(diagram.getByText(guide.my_device)).toBeTruthy()
    expect(diagram.getByText(guide.another_device)).toBeTruthy()
    const help = diagram.getByRole('button', {
      name: locale.first_run.how_it_works,
    })
    expect(help.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(help)
    expect(help.getAttribute('aria-expanded')).toBe('true')
    expect(
      diagram.getByText(guide.faq_encryption).closest('[hidden]'),
    ).toBeFalsy()
    await fireEvent.click(help)
    expect(help.getAttribute('aria-expanded')).toBe('false')
    expect(view.queryByRole('list', { name: guide.progress })).toBeFalsy()
    expect(view.queryByText(guide.personal_vault)).toBeFalsy()
    expect(within(dataPath).getByText(guide.my_own_cloud)).toBeTruthy()
    expect(view.queryByText(guide.create_offline)).toBeFalsy()

    expect(view.getAllByRole('figure')).toEqual([dataPath])
    expect(onCreate).not.toHaveBeenCalled()
    expect(onConnectStorage).not.toHaveBeenCalled()
    await fireEvent.click(
      view.getByRole('button', { name: locale.first_run.create }),
    )
    expect(onCreate).toHaveBeenCalledWith(locale.first_run.name_placeholder)
    expect(vault.firstRun).toBe(FirstRunStage.Protect)
  },
)

test.each([enLocale, ruLocale])(
  'explains each location without configuring the vault',
  async (locale) => {
    const { view, onCreate, onConnectStorage } = welcome(locale)
    const diagram = within(view.getByRole('figure'))
    const guide = locale.first_run.guide
    const cloud = diagram.getByRole('button', {
      name: guide.my_own_cloud + ' ' + guide.cloud_examples,
    })
    const cue = cloud.querySelector('.location-label svg')
    expect(cue?.getAttribute('aria-hidden')).toBe('true')
    expect(cloud.getAttribute('aria-expanded')).toBe('false')
    await fireEvent.click(cloud)
    expect(cloud.getAttribute('aria-expanded')).toBe('true')
    expect(cloud.querySelector('.location-label svg')).toBe(cue)
    const cloudDetails = diagram.getByRole('region', {
      name: guide.detail_cloud,
    })
    expect(cloudDetails.id).toBe(cloud.getAttribute('aria-controls'))
    const options = within(
      diagram.getByRole('radiogroup', { name: guide.detail_cloud }),
    )
    const sync = options.getByRole('radio', { name: guide.my_cloud })
    const offline = options.getByRole('radio', { name: guide.detail_offline })
    expect(options.getAllByRole('radio')).toEqual([sync, offline])
    expect(options.getByRole('radio', { checked: true })).toBe(sync)
    expect(diagram.getByRole('status').textContent).toContain(guide.detail_sync)
    await fireEvent.click(offline)
    expect(options.getByRole('radio', { checked: true })).toBe(offline)
    expect(diagram.getByRole('status').textContent).toContain(
      guide.detail_local,
    )
    expect(cloud.textContent?.trim()).toBe(guide.detail_offline)
    expect(
      diagram.queryByText(locale.first_run.local_first.optional_sync),
    ).toBeFalsy()
    await fireEvent.click(sync)
    expect(
      diagram.getByText(locale.first_run.local_first.optional_sync),
    ).toBeTruthy()
    expect(cloud.textContent?.trim()).toBe(guide.my_own_cloud)
    await fireEvent.click(offline)
    const device = diagram.getByRole('button', { name: guide.my_device })
    await fireEvent.click(device)
    expect(cloud.getAttribute('aria-expanded')).toBe('false')
    expect(diagram.getByRole('region', { name: guide.detail_device })).toBe(
      cloudDetails,
    )
    expect(cloud.textContent?.trim()).toBe(guide.my_own_cloud)
    expect(diagram.getByText(locale.first_run.diagram_passkey)).toBeTruthy()
    expect(diagram.getByText(guide.detail_unlock_app)).toBeTruthy()
    expect(diagram.getByText(guide.detail_keyring)).toBeTruthy()
    const others = diagram.getByRole('button', { name: guide.another_device })
    await fireEvent.click(others)
    expect(device.getAttribute('aria-expanded')).toBe('false')
    expect(diagram.getByText(guide.detail_invite)).toBeTruthy()
    expect(diagram.getByText(guide.detail_recovery)).toBeTruthy()
    expect(diagram.getByText(guide.detail_copy)).toBeTruthy()
    await fireEvent.click(
      diagram.getByRole('button', { name: guide.detail_close }),
    )
    expect(document.activeElement).toBe(others)
    expect(others.getAttribute('aria-expanded')).toBe('false')
    expect(diagram.queryByRole('region')).toBeFalsy()
    await fireEvent.click(cloud)
    expect(
      diagram.getByRole('radio', { name: guide.my_cloud, checked: true }),
    ).toBeTruthy()
    const help = diagram.getByRole('button', {
      name: locale.first_run.how_it_works,
    })
    await fireEvent.click(help)
    expect(cloud.getAttribute('aria-expanded')).toBe('false')
    expect(diagram.getByText(guide.nook_sync)).toBeTruthy()
    await fireEvent.click(
      diagram.getByRole('button', { name: guide.cloud_example }),
    )
    expect(diagram.getByRole('status').textContent).toContain(guide.cloud_local)
    await fireEvent.click(
      diagram.getByRole('button', { name: guide.cloud_demo }),
    )
    expect(diagram.queryByRole('status')).toBeFalsy()
    await fireEvent.click(help)
    expect(cloud.textContent?.trim()).toBe(guide.my_own_cloud)
    expect(onCreate).not.toHaveBeenCalled()
    expect(onConnectStorage).not.toHaveBeenCalled()
  },
)

// Each route starts at the welcome screen. Keep role queries scoped to the
// rendered panel, and read fresh elements only after a navigation replaces it.
async function openReturning(locale: typeof enLocale) {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(locale)
  const props = {
    vault,
    isBusy: false,
    isVerifying: false,
    onCreate: vi.fn(),
    onUseEnrollmentCode: vi.fn(),
    onConnectStorage: vi.fn(),
  }
  const view = render(FirstVaultStart, props)
  const welcomeButton = () =>
    within(view.getByTestId('setup-actions')).getByRole('button', {
      name: locale.first_run.already_use_nook,
    })
  expect(
    view.queryAllByRole('heading', { name: locale.first_run.returning }),
  ).toHaveLength(0)
  await fireEvent.click(welcomeButton())
  const routes = within(
    view.getByRole('region', { name: locale.first_run.returning }),
  )
  const invite = () =>
    within(view.getByTestId('receiver-actions')).getByRole('button', {
      name: locale.first_run.path_add_device,
      description: '',
    })
  const backup = () =>
    within(view.getByTestId('receiver-actions')).getByRole('button', {
      name: locale.first_run.path_recover,
      description: '',
    })
  return { view, props, routes, welcomeButton, invite, backup }
}

test.each([enLocale, ruLocale])(
  'shows device steps and restores welcome focus on Back',
  async (locale) => {
    const { view, routes, welcomeButton, invite, backup } =
      await openReturning(locale)
    expect(
      routes.getByRole('heading', {
        level: 1,
        name: locale.first_run.returning,
      }),
    ).toBe(document.activeElement)
    expect(
      view.queryAllByRole('button', { name: locale.first_run.create }),
    ).toHaveLength(0)
    expect(view.queryAllByTestId('setup-guide')).toHaveLength(0)
    expect(view.queryAllByTestId('login-access-check-link')).toHaveLength(0)
    const back = routes.getByRole('button', { name: locale.first_run.back })
    const receiver = within(view.getByTestId('receiver-steps'))
    const [connect, save] = receiver.getAllByRole('listitem')
    expect(connect?.textContent).toContain(locale.receiver.connect_device)
    expect(connect?.getAttribute('aria-current')).toBe('step')
    expect(save?.textContent).toContain(locale.receiver.save_offline)
    expect(
      within(view.getByTestId('receiver-actions')).getAllByRole('button'),
    ).toEqual([invite(), backup()])
    expect(
      within(view.getByTestId('setup-navigation')).getByRole('button'),
    ).toBe(back)
    await fireEvent.click(back)
    expect(welcomeButton()).toBe(document.activeElement)
  },
)

test.each([enLocale, ruLocale])(
  'restores focus after leaving an invite and escaping the route chooser',
  async (locale) => {
    const { view, props, invite, welcomeButton } = await openReturning(locale)
    expect(props.onConnectStorage).not.toHaveBeenCalled()
    await fireEvent.click(invite())
    expect(view.getByRole('heading', { name: locale.join.title })).toBe(
      document.activeElement,
    )
    expect(props.onUseEnrollmentCode).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('join-back'))
    const restoredInvite = invite()
    expect(restoredInvite).toBe(document.activeElement)
    await fireEvent.keyDown(restoredInvite, { key: 'Escape' })
    expect(welcomeButton()).toBe(document.activeElement)
  },
)

test.each([enLocale, ruLocale])(
  'opens recovery once and disables both routes while busy',
  async (locale) => {
    const { view, props, invite, backup } = await openReturning(locale)
    await fireEvent.click(backup())
    expect(props.onConnectStorage).toHaveBeenCalledOnce()
    expect(props.onCreate).not.toHaveBeenCalled()
    await view.rerender({ ...props, isBusy: true })
    expect(invite().matches(':disabled')).toBe(true)
    expect(backup().matches(':disabled')).toBe(true)
  },
)

test('offers backup on returning when this client cannot redeem invitations', async () => {
  const vault = VaultStateTestFixture.create()
  vault.translations = JSON.stringify(enLocale)
  const onConnectStorage = vi.fn()
  const view = render(FirstVaultStart, {
    vault,
    isBusy: false,
    isVerifying: false,
    onCreate: vi.fn(),
    onConnectStorage,
  })
  await fireEvent.click(
    view.getByRole('button', { name: enLocale.first_run.already_use_nook }),
  )
  expect(view.queryAllByTestId('login-join-keyring-btn')).toHaveLength(0)
  await fireEvent.click(
    view.getByRole('button', { name: enLocale.first_run.path_recover }),
  )
  expect(onConnectStorage).toHaveBeenCalledOnce()
})
