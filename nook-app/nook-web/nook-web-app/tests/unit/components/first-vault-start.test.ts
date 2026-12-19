import { expectDiagramTitle } from './setup-diagram-title'
import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { afterEach, expect, test, vi } from 'vitest'
import {
  DeviceProtectionStatus,
  NookVaultManager,
  NookDevicePassphraseSetup,
} from '$app-wasm'
import {
  DeviceProtectionActions,
  DeviceProtectionActionOutcome,
} from '$lib/vault/device-protection.svelte'
import { tick } from 'svelte'
import { en as enLocale, ru as ruLocale } from '../../fixtures/locales'
import { FirstRunStage } from '$lib/vault/state/ui.svelte'
import FirstVaultStart from '$lib/components/login/FirstVaultStart.svelte'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

afterEach(() => {
  vi.restoreAllMocks()
})

/** A panel's own controls; the shared diagram above it has its own. */
function panelControls(panel: HTMLElement): HTMLElement[] {
  return within(panel)
    .getAllByRole('button')
    .filter((button) => !button.closest('figure'))
}

function welcome(locale: typeof enLocale) {
  const vault = VaultStateTestFixture.create()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
  vault.isInitializing = false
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
  'offers creation before the two inline setup choices',
  async (locale) => {
    const create = vi.spyOn(
      DeviceProtectionActions.prototype,
      'setupDeviceProtection',
    )
    const { vault, view, onCreate, onConnectStorage } = welcome(locale)
    create.mockImplementation(async () => {
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      return DeviceProtectionActionOutcome.Ready
    })
    const register = view.getByRole('button', {
      name: locale.first_run.create_my_vault,
      description: locale.first_run.passwordless_description,
    })
    expect(view.queryByTestId('first-run-create-keyring-btn')).toBeFalsy()
    const enrollment = view.getByRole('form', {
      name: locale.first_run.new_vault,
    })
    const form = within(enrollment)
    const shared = within(view.getByTestId('welcome-passwordless'))
    expect(
      shared.getByRole('heading', {
        level: 2,
        name: locale.first_run.passwordless_login,
      }),
    ).toBeTruthy()
    expect(register.getAttribute('aria-describedby')).toBe(
      'passwordless-login-hint',
    )
    const pin = form.getByRole('button', {
      name: locale.device_protection.device_passphrase_choice,
      description: locale.first_run.device_passphrase_tile_hint,
    })
    expect(pin.hasAttribute('aria-haspopup')).toBe(false)
    const open = form.getByRole('button', {
      name: locale.first_run.open_vault,
    })
    expect(open.hasAttribute('aria-haspopup')).toBe(false)
    expect(view.queryByRole('dialog')).toBeFalsy()
    expect(form.getAllByRole('button')).toEqual([register, open, pin])
    expect(form.queryByText(locale.first_run.or, { exact: true })).toBeFalsy()
    const bar = within(form.getByTestId('welcome-action-bar'))
    expect(bar.getAllByRole('button')).toEqual([open, pin])
    expect(view.queryAllByTestId('returning-vault-routes')).toHaveLength(0)
    expect(view.queryAllByTestId('login-access-check-link')).toHaveLength(0)
    const labels = locale.first_run.local_first
    const dataPath = view.getByRole('figure', {
      name: labels.diagram_description,
    })
    const guide = locale.first_run.guide
    expectDiagramTitle(
      view.getByTestId('welcome-diagram'),
      locale.first_run.title,
    )
    const diagram = within(dataPath)
    expect(
      diagram.getByRole('img', { name: guide.encrypted_copy }),
    ).toBeTruthy()
    expect(diagram.getByRole('img', { name: guide.device_series })).toBeTruthy()
    expect(diagram.getAllByRole('img')).toHaveLength(2)
    expect(diagram.getByText(guide.my_device)).toBeTruthy()
    expect(diagram.getByText(guide.another_device)).toBeTruthy()
    // The principles explain Nook in place; no help toggle hides them.
    expect(view.queryByTestId('welcome-how-it-works')).toBeFalsy()
    expect(view.getByText(guide.faq_encryption).closest('[hidden]')).toBeFalsy()
    expect(view.queryByRole('list', { name: guide.progress })).toBeFalsy()
    expect(view.queryByText(guide.personal_vault)).toBeFalsy()
    expect(
      diagram.getByRole('switch', { name: guide.detail_cloud, checked: true }),
    ).toBeTruthy()

    expect(view.getAllByRole('figure')).toEqual([dataPath])
    expect(onCreate).not.toHaveBeenCalled()
    expect(onConnectStorage).not.toHaveBeenCalled()
    const submit = new Event('submit', { bubbles: true, cancelable: true })
    await fireEvent(enrollment, submit)
    expect(submit.defaultPrevented).toBe(true)
    register.focus()
    expect(create).not.toHaveBeenCalled()
    await fireEvent.click(register)
    expect(create).toHaveBeenCalledExactlyOnceWith({
      initializeSession: true,
      welcomeRegistration: true,
    })
    await waitFor(() =>
      expect(onCreate).toHaveBeenCalledExactlyOnceWith(
        locale.first_run.name_placeholder,
      ),
    )
    expect(vault.firstRun).toBe(FirstRunStage.Protect)
  },
)

test.each([enLocale, ruLocale])(
  'explains each location without configuring the vault',
  async (locale) => {
    const { view, onCreate, onConnectStorage } = welcome(locale)
    const diagram = within(view.getByRole('figure'))
    const guide = locale.first_run.guide
    expect(guide.cloud_examples).toContain(locale.provider_picker.icloud)
    expect(guide.cloud_examples).not.toContain(guide.s3_brand)
    const cloud = diagram.getByRole('switch', {
      name: guide.detail_cloud,
      checked: true,
      description: [
        guide.my_own_cloud,
        guide.cloud_examples,
        guide.detail_sync,
      ].join(' '),
    })
    expect(diagram.queryByRole('radiogroup')).toBeFalsy()
    await fireEvent.click(cloud)
    expect(
      diagram.getByRole('switch', {
        name: guide.detail_cloud,
        checked: false,
        description: guide.detail_offline + ' ' + guide.detail_local,
      }),
    ).toBe(cloud)
    const device = diagram.getByRole('button', { name: guide.my_device })
    await fireEvent.click(device)
    expect(diagram.getByRole('region', { name: guide.detail_device }).id).toBe(
      device.getAttribute('aria-controls'),
    )
    expect(cloud.textContent?.trim()).toBe(guide.detail_offline)
    await fireEvent.click(cloud)
    expect(cloud.getAttribute('aria-checked')).toBe('true')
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
    expect(diagram.getAllByRole('switch')).toHaveLength(1)
    expect(cloud.textContent?.trim()).toBe(guide.my_own_cloud)
    expect(onCreate).not.toHaveBeenCalled()
    expect(onConnectStorage).not.toHaveBeenCalled()
  },
)

test('only animates a visible welcome diagram with cloud enabled', async () => {
  const disconnect = vi.fn()
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false)
  // Each link carries its own packet, so each link observes its own track.
  const observers: ((inView: boolean) => void)[] = []
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(notify: (entries: { isIntersecting: boolean }[]) => void) {
        observers.push((isIntersecting) => notify([{ isIntersecting }]))
      }
      observe = vi.fn()
      disconnect = disconnect
    },
  )
  try {
    const { view } = welcome(enLocale)
    const cloud = view.getByRole('switch', {
      name: enLocale.first_run.guide.detail_cloud,
    })
    const packets = () => [
      ...view.container.querySelectorAll('.sync-track .packet'),
    ]
    const visible = () =>
      packets().map((packet) => packet.classList.contains('visible'))
    const intersect = (link: number, inView: boolean) => {
      const notify = observers[link]
      if (!notify) throw new Error('Missing sync link observer')
      notify(inView)
    }
    expect(packets()).toHaveLength(2)
    expect(observers).toHaveLength(2)
    expect(visible()).toEqual([false, false])
    intersect(0, true)
    await tick()
    expect(visible()).toEqual([true, false])
    intersect(1, true)
    await tick()
    expect(visible()).toEqual([true, true])
    hidden.mockReturnValue(true)
    document.dispatchEvent(new Event('visibilitychange'))
    await tick()
    expect(visible()).toEqual([false, false])
    hidden.mockReturnValue(false)
    document.dispatchEvent(new Event('visibilitychange'))
    await tick()
    expect(visible()).toEqual([true, true])
    for (const notify of observers) notify(false)
    await tick()
    expect(visible()).toEqual([false, false])
    await fireEvent.click(cloud)
    expect(packets()).toHaveLength(0)
    expect(disconnect).toHaveBeenCalledTimes(2)
    await fireEvent.click(cloud)
    expect(packets()).toHaveLength(2)
    expect(observers).toHaveLength(4)
    view.unmount()
    expect(disconnect).toHaveBeenCalledTimes(4)
  } finally {
    vi.unstubAllGlobals()
    hidden.mockRestore()
  }
})

test('locks vault selection until a pending passkey request settles', async () => {
  const { view, onCreate } = welcome(enLocale)
  let settle: (result: DeviceProtectionActionOutcome) => void = () => {}
  const request = new Promise<DeviceProtectionActionOutcome>((resolve) => {
    settle = resolve
  })
  vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupDeviceProtection',
  ).mockReturnValueOnce(request)
  const existing = view.getByTestId('welcome-returning')
  await fireEvent.click(view.getByTestId('device-protection-setup-btn'))
  expect(existing.matches(':disabled')).toBe(true)
  await fireEvent.click(existing)
  expect(view.queryByTestId('returning-vault-routes')).toBeFalsy()
  settle(DeviceProtectionActionOutcome.RegistrationIncomplete)
  await waitFor(() => expect(existing.matches(':disabled')).toBe(false))
  await fireEvent.click(existing)
  expect(await view.findByTestId('returning-vault-routes')).toBeTruthy()
  expect(onCreate).not.toHaveBeenCalled()
})

test('a registration completed in another session cannot start setup', async () => {
  const { vault, view, onCreate } = welcome(enLocale)
  const create = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
    .mockImplementation(async () => {
      await tick()
      vault.sessionEpoch += 1
      vault.deviceProtectionStatus = DeviceProtectionStatus.Unlocked
      return DeviceProtectionActionOutcome.Ready
    })
  await fireEvent.click(view.getByTestId('device-protection-setup-btn'))
  await waitFor(() =>
    expect(create).toHaveResolvedWith(DeviceProtectionActionOutcome.Ready),
  )
  expect(vault.deviceProtectionReady).toBe(true)
  expect(vault.firstRun).toBe(FirstRunStage.Off)
  expect(onCreate).not.toHaveBeenCalled()
})

test('device passphrase starts directly and saved passkeys live with returning routes', async () => {
  const create = vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupDeviceProtection',
  )
  const { view } = welcome(enLocale)
  const bar = within(view.getByTestId('welcome-action-bar'))
  expect(
    bar.getByTestId('device-protection-device-passphrase-choice'),
  ).toBeTruthy()
  expect(
    view.queryByTestId('device-protection-use-existing-choice'),
  ).toBeFalsy()
  await fireEvent.click(bar.getByTestId('welcome-returning'))
  const panel = await view.findByRole('region', {
    name: enLocale.first_run.open_your_vault,
  })
  const back = within(panel).getByRole('button', { name: enLocale.common.back })
  expect(
    within(panel).getByTestId('device-protection-use-existing-choice'),
  ).toBeTruthy()
  expect(
    view.queryByTestId('device-protection-device-passphrase-choice'),
  ).toBeFalsy()
  expect(view.queryByTestId('device-protection-settings-toggle')).toBeFalsy()
  expect(view.queryByTestId('device-protection-label-input')).toBeFalsy()
  expect(view.queryByTestId('mode-group-device')).toBeFalsy()
  await fireEvent.click(back)
  await waitFor(() =>
    expect(view.getByTestId('welcome-returning')).toBe(document.activeElement),
  )
  expect(create).not.toHaveBeenCalled()
})

async function incompleteRegistration(locale: typeof enLocale) {
  const create = vi
    .spyOn(DeviceProtectionActions.prototype, 'setupDeviceProtection')
    .mockResolvedValueOnce(DeviceProtectionActionOutcome.RegistrationIncomplete)
    .mockResolvedValue(DeviceProtectionActionOutcome.Incomplete)
  const use = vi
    .spyOn(DeviceProtectionActions.prototype, 'prepareFirstDevice')
    .mockResolvedValue(DeviceProtectionActionOutcome.PasskeyNotAllowed)
  const result = welcome(locale)
  const { view, vault } = result
  const register = view.getByTestId('device-protection-setup-btn')
  await fireEvent.click(register)
  const status = await view.findByTestId('passkey-incomplete')
  expect(status.getAttribute('role')).toBe('status')
  expect(status.textContent?.trim()).toBe(locale.first_run.passkey_incomplete)
  expect(
    view.getByRole('button', {
      name: locale.first_run.retry_passkey,
      description: locale.first_run.passkey_incomplete,
    }),
  ).toBe(register)
  await waitFor(() => expect(document.activeElement).toBe(register))
  expect(vault.firstRun).toBe(FirstRunStage.Off)
  expect(create).toHaveBeenCalledOnce()
  expect(use).not.toHaveBeenCalled()
  return { ...result, create, use }
}

test.each([enLocale, ruLocale])(
  'keeps the registration choice until an explicit retry',
  async (locale) => {
    const { view, create, use, onCreate } = await incompleteRegistration(locale)
    const options = view.getByTestId('welcome-returning')
    expect(options.hasAttribute('aria-haspopup')).toBe(false)
    const savedChoice = {
      name: locale.device_protection.existing_passkey_alternative_action,
      description: locale.first_run.existing_passkey_hint,
    }
    expect(view.getByRole('button', savedChoice)).toBeTruthy()
    expect(
      view.getByRole('button', {
        name: locale.device_protection.device_passphrase_choice,
        description: locale.first_run.device_passphrase_tile_hint,
      }),
    ).toBeTruthy()
    await fireEvent.click(options)
    const panel = await view.findByRole('region', {
      name: locale.first_run.open_your_vault,
    })
    expect(
      view.getAllByTestId('device-protection-use-existing-choice'),
    ).toEqual([within(panel).getByRole('button', savedChoice)])
    await fireEvent.click(
      within(panel).getByRole('button', { name: locale.common.back }),
    )
    await waitFor(() =>
      expect(view.getByTestId('welcome-returning')).toBe(
        document.activeElement,
      ),
    )
    expect(
      view.getByRole('button', { name: locale.first_run.open_vault }),
    ).toBeTruthy()
    expect(view.getByTestId('passkey-incomplete')).toBeTruthy()
    expect(create).toHaveBeenCalledOnce()
    const register = view.getByRole('button', {
      name: locale.first_run.retry_passkey,
      description: locale.first_run.passkey_incomplete,
    })
    await fireEvent.click(register)
    expect(create).toHaveBeenCalledTimes(2)
    expect(use).not.toHaveBeenCalled()
    expect(view.queryByTestId('passkey-incomplete')).toBeFalsy()
    expect(
      view.getByRole('button', {
        name: locale.first_run.create_my_vault,
      }),
    ).toBe(register)
    expect(onCreate).not.toHaveBeenCalled()
  },
)

test('interrupted retry authentication returns focus to the setup launcher', async () => {
  const { view, create, use, onCreate } = await incompleteRegistration(enLocale)
  await fireEvent.click(
    view.getByTestId('device-protection-use-existing-choice'),
  )
  await waitFor(() =>
    expect(document.activeElement).toBe(view.getByTestId('welcome-returning')),
  )
  expect(view.queryByTestId('passkey-incomplete')).toBeFalsy()
  expect(use).toHaveBeenCalledOnce()
  expect(create).toHaveBeenCalledOnce()
  expect(onCreate).not.toHaveBeenCalled()
})

test('checking existing vault routes hides and restores retry without another prompt', async () => {
  const { view, create, use } = await incompleteRegistration(enLocale)
  const open = view.getByTestId('welcome-returning')
  await fireEvent.click(open)
  const panel = await view.findByRole('region', {
    name: enLocale.first_run.open_your_vault,
  })
  expect(view.queryByTestId('passkey-incomplete')).toBeFalsy()
  expect(
    within(panel).getByTestId('device-protection-use-existing-choice'),
  ).toBeTruthy()
  await fireEvent.click(
    within(panel).getByRole('button', {
      name: enLocale.common.back,
    }),
  )
  expect(await view.findByTestId('passkey-incomplete')).toBeTruthy()
  expect(view.getByTestId('device-protection-use-existing-choice')).toBeTruthy()
  expect(create).toHaveBeenCalledOnce()
  expect(use).not.toHaveBeenCalled()
})

test('leaving the revealed words releases each setup once and refocuses its launcher', async () => {
  const { vault, view, onCreate } = welcome(enLocale)
  vault.openManager(new NookVaultManager())
  VaultStateTestFixture.runStorageImmediately(vault)
  const free = vi.spyOn(NookDevicePassphraseSetup.prototype, 'free')
  for (const count of [1, 2]) {
    await fireEvent.click(
      view.getByTestId('device-protection-device-passphrase-choice'),
    )
    await view.findByTestId('device-protection-device-passphrase-words')
    const back = view.getByTestId('device-protection-device-passphrase-cancel')
    back.focus()
    await fireEvent.click(back)
    await waitFor(() =>
      expect(document.activeElement).toBe(
        view.getByTestId('device-protection-device-passphrase-choice'),
      ),
    )
    expect(free).toHaveBeenCalledTimes(count)
  }
  expect(onCreate).not.toHaveBeenCalled()
})

test('cancelling pending word generation restores focus to its choice', async () => {
  const generate = vi
    .spyOn(DeviceProtectionActions.prototype, 'beginDevicePassphrase')
    .mockImplementation(() => new Promise<never>(() => {}))
  const { view, onCreate } = await incompleteRegistration(enLocale)
  expect(generate).not.toHaveBeenCalled()
  await fireEvent.click(
    await view.findByTestId('device-protection-device-passphrase-choice'),
  )
  expect(generate).toHaveBeenCalledOnce()
  await waitFor(() =>
    expect(view.queryByTestId('welcome-returning')).toBeFalsy(),
  )
  const back = await view.findByTestId(
    'device-protection-device-passphrase-cancel',
  )
  expect(view.getByRole('button', { name: enLocale.common.back })).toBe(back)
  await fireEvent.click(back)
  await waitFor(() =>
    expect(document.activeElement).toBe(
      view.getByTestId('device-protection-device-passphrase-choice'),
    ),
  )
  expect(view.queryByTestId('passkey-incomplete')).toBeFalsy()
  expect(onCreate).not.toHaveBeenCalled()
})

test.each(['Back', 'unmount'])(
  '%s releases provisional passkey setup without publishing a device',
  async (exit) => {
    const free = vi.fn()
    const prepare = vi
      .spyOn(DeviceProtectionActions.prototype, 'prepareFirstDevice')
      .mockImplementation(async ({ onPrepared }) => {
        onPrepared({ free, [Symbol.dispose]: free })
        return DeviceProtectionActionOutcome.Ready
      })
    const commit = vi.spyOn(
      DeviceProtectionActions.prototype,
      'commitFirstDevice',
    )
    const { vault, view, onCreate } = welcome(enLocale)
    await fireEvent.click(view.getByTestId('welcome-returning'))
    await fireEvent.click(
      await view.findByTestId('device-protection-use-existing-choice'),
    )
    const back = await view.findByTestId('setup-local-back')
    expect(free).not.toHaveBeenCalled()
    if (exit === 'Back') {
      await fireEvent.click(back)
      await waitFor(() =>
        expect(document.activeElement).toBe(
          view.getByTestId('device-protection-setup-btn'),
        ),
      )
      expect(
        view.getByTestId('device-protection-device-passphrase-choice'),
      ).toBeTruthy()
      expect(view.getByTestId('welcome-returning')).toBeTruthy()
    }
    view.unmount()
    expect(free).toHaveBeenCalledOnce()
    expect(prepare).toHaveBeenCalledOnce()
    expect(commit).not.toHaveBeenCalled()
    expect(onCreate).not.toHaveBeenCalled()
    expect(vault.deviceProtectionStatus).toBe(DeviceProtectionStatus.Missing)
    expect(vault.firstRun).toBe(FirstRunStage.Off)
  },
)

test('an interrupted existing passkey request never starts registration', async () => {
  const create = vi.spyOn(
    DeviceProtectionActions.prototype,
    'setupDeviceProtection',
  )
  const use = vi
    .spyOn(DeviceProtectionActions.prototype, 'prepareFirstDevice')
    .mockResolvedValue(DeviceProtectionActionOutcome.PasskeyNotAllowed)
  const { view, onCreate } = welcome(enLocale)
  await fireEvent.click(view.getByTestId('welcome-returning'))
  const existing = await view.findByTestId(
    'device-protection-use-existing-choice',
  )
  expect(use).not.toHaveBeenCalled()
  await fireEvent.click(existing)
  expect(use).toHaveBeenCalledOnce()
  expect(create).not.toHaveBeenCalled()
  expect(onCreate).not.toHaveBeenCalled()
  await waitFor(() =>
    expect(document.activeElement).toBe(view.getByTestId('welcome-returning')),
  )
})

// Each route starts at the welcome screen. Keep role queries scoped to the
// rendered panel, and read fresh elements only after a navigation replaces it.
async function openReturning(locale: typeof enLocale) {
  const vault = VaultStateTestFixture.create()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
  vault.isInitializing = false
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
  await fireEvent.click(
    view.getByRole('button', { name: locale.first_run.open_vault }),
  )
  await view.findByRole('region', { name: locale.first_run.open_your_vault })
  const routes = () =>
    within(view.getByRole('region', { name: locale.first_run.existing_vault }))
  const invite = () =>
    routes().getByRole('button', {
      name: locale.first_run.path_add_device,
      description: locale.first_run.invitation_hint,
    })
  const backup = () =>
    routes().getByRole('button', {
      name: locale.first_run.path_recover,
      description: locale.first_run.backup_hint,
    })
  return { view, props, invite, backup }
}

test.each([enLocale, ruLocale])(
  'shows invitation and recovery in place of the initial welcome actions',
  async (locale) => {
    const { view, props, invite, backup } = await openReturning(locale)
    expectDiagramTitle(
      view.getByTestId('welcome-diagram'),
      locale.first_run.title,
    )
    const panel = view.getByRole('region', {
      name: locale.first_run.open_your_vault,
    })
    expect(view.queryByTestId('welcome-passwordless')).toBeFalsy()
    expect(panelControls(panel)).toEqual([
      within(panel).getByRole('button', { name: locale.common.back }),
      within(panel).getByTestId('device-protection-use-existing-choice'),
      invite(),
      backup(),
    ])
    expect(
      within(panel).getByRole('heading', {
        name: locale.first_run.open_your_vault,
      }),
    ).toBeTruthy()
    expect(view.queryByTestId('welcome-returning-back')).toBeFalsy()
    expect(view.queryByTestId('login-access-check-link')).toBeFalsy()
    expect(view.queryByTestId('device-protection-setup-btn')).toBeFalsy()
    expect(view.queryByTestId('welcome-action-bar')).toBeFalsy()
    expect(view.queryByRole('dialog')).toBeFalsy()
    await fireEvent.click(
      within(panel).getByRole('button', { name: locale.common.back }),
    )
    await waitFor(() =>
      expect(view.getByTestId('welcome-returning')).toBe(
        document.activeElement,
      ),
    )
    expect(view.getByTestId('device-protection-setup-btn')).toBeTruthy()
    expect(props.onCreate).not.toHaveBeenCalled()
    expect(props.onConnectStorage).not.toHaveBeenCalled()
  },
)

test.each([enLocale, ruLocale])(
  'restores focus to the invitation action after Back',
  async (locale) => {
    const { view, props, invite } = await openReturning(locale)
    expect(props.onConnectStorage).not.toHaveBeenCalled()
    await fireEvent.click(invite())
    expectDiagramTitle(
      view.getByTestId('setup-diagram'),
      locale.first_run.title,
    )
    await waitFor(() =>
      expect(
        view.getByRole('heading', { name: locale.login.email_invite_title }),
      ).toBe(document.activeElement),
    )
    expect(props.onUseEnrollmentCode).not.toHaveBeenCalled()
    await fireEvent.click(view.getByTestId('join-back'))
    await waitFor(() => expect(invite()).toBe(document.activeElement))
    expect(
      view.getByRole('region', { name: locale.first_run.open_your_vault }),
    ).toBeTruthy()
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
    expect(
      view.getByTestId('welcome-existing-routes-back').matches(':disabled'),
    ).toBe(true)
    expect(backup().matches(':disabled')).toBe(true)
  },
)

test('offers backup on returning when this client cannot redeem invitations', async () => {
  const vault = VaultStateTestFixture.create()
  vault.deviceProtectionStatus = DeviceProtectionStatus.Missing
  vault.isInitializing = false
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
    view.getByRole('button', { name: enLocale.first_run.open_vault }),
  )
  expect(view.queryAllByTestId('login-join-keyring-btn')).toHaveLength(0)
  await fireEvent.click(
    await view.findByRole('button', { name: enLocale.first_run.path_recover }),
  )
  expect(onConnectStorage).toHaveBeenCalledOnce()
})
