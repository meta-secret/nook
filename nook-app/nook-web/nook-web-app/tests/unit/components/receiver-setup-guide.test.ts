import { expectDiagramTitle } from './setup-diagram-title'
import { fireEvent, render, waitFor, within } from '@testing-library/svelte'
import { expect, test, vi } from 'vitest'
import { ColorMode } from '$lib/app/theme'
import AppHeader from '$lib/components/app/AppHeader.svelte'
import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
import { en, ru } from '../../fixtures/locales'
import ReceiverSetupGuide from '$lib/components/join/ReceiverSetupGuide.svelte'
import {
  ReceiverJoinStep,
  ReceiverStage,
} from '$lib/components/join/receiver-stage'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

test.each([en, ru])(
  'keeps the two receiver milestones legible through link, cloud and offline save',
  async (locale) => {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(locale)
    const view = render(ReceiverSetupGuide, {
      vault,
      stage: ReceiverStage.Unavailable,
    })
    const labels = locale.receiver
    const current = () => {
      const diagram = view.getByTestId('setup-diagram')
      expectDiagramTitle(diagram, locale.first_run.title)
      const active = diagram.querySelectorAll('.location[aria-current="step"]')
      expect(active).toHaveLength(1)
      return active[0]?.querySelector('.location-label')?.textContent?.trim()
    }
    const figure = within(
      view.getByRole('figure', { name: labels.neutral_diagram }),
    )
    expect(
      figure.getAllByRole('img', {
        name: locale.first_run.guide.encrypted_copy,
      }),
    ).toHaveLength(1)
    expect(figure.queryByText(labels.other_device)).toBeFalsy()
    expect(figure.getByText(locale.first_run.guide.my_device)).toBeTruthy()
    expect(
      figure.queryAllByRole('img', {
        name: locale.first_run.guide.device_series,
      }),
    ).toHaveLength(1)
    expect(figure.getByText(locale.first_run.guide.my_cloud)).toBeTruthy()
    expect(figure.getByText(locale.first_run.guide.another_device)).toBeTruthy()
    expect(current()).toBe(locale.first_run.guide.another_device)
    expect(
      view.getByRole('heading', { level: 2, name: labels.unavailable }),
    ).toBeTruthy()
    expect(view.getByRole('status').textContent).toContain(
      labels.unavailable_hint,
    )
    const steps = view.getByRole('list', {
      name: locale.first_run.guide.progress,
    })
    expect(steps.getAttribute('start')).toBe('4')
    const [link, cloud] = within(steps).getAllByRole('listitem')
    expect(link?.getAttribute('aria-current')).toBe('step')
    expect(link?.textContent).toContain(labels.connect_device)

    await view.rerender({
      vault,
      stage: ReceiverStage.Connect,
      fromInvite: true,
    })
    expect(view.getByRole('figure', { name: labels.diagram })).toBeTruthy()
    expect(view.queryByText(labels.invite_sender)).toBeFalsy()
    expect(link?.getAttribute('aria-current')).toBe('step')
    expect(cloud?.hasAttribute('aria-current')).toBe(false)
    expect(cloud?.textContent).toContain(labels.save_offline)

    const guide = locale.first_run.guide
    for (const [joinStep, expected] of [
      [ReceiverJoinStep.Link, guide.another_device],
      [ReceiverJoinStep.Protect, guide.my_device],
      [ReceiverJoinStep.Passphrase, guide.another_device],
      [ReceiverJoinStep.Cloud, guide.my_cloud],
      [ReceiverJoinStep.Sync, guide.my_cloud],
    ] as const) {
      await view.rerender({
        vault,
        stage: ReceiverStage.Connect,
        fromInvite: true,
        joinStep,
      })
      expect(current()).toBe(expected)
    }
    await view.rerender({
      vault,
      stage: ReceiverStage.Connect,
      driveInvite: true,
      joinStep: ReceiverJoinStep.Link,
    })
    expect(current()).toBe(guide.my_cloud)
    await view.rerender({
      vault,
      stage: ReceiverStage.SaveOffline,
      joinStep: false,
    })
    expect(current()).toBe(guide.my_device)
    expect(link?.hasAttribute('aria-current')).toBe(false)
    expect(cloud?.getAttribute('aria-current')).toBe('step')
    expect(cloud?.textContent).toContain(labels.save_offline)
    expect(
      view.queryByRole('heading', {
        name: locale.first_run.guide.setup_complete,
      }),
    ).toBeFalsy()

    await view.rerender({
      vault,
      stage: ReceiverStage.SaveOffline,
      syncing: true,
    })
    expect(current()).toBe(guide.my_cloud)
    await view.rerender({ vault, stage: ReceiverStage.Saved, syncing: false })
    expect(current()).toBe(guide.my_device)
    expect(cloud?.hasAttribute('aria-current')).toBe(false)
    expect(cloud?.classList.contains('done')).toBe(true)
    expect(cloud?.textContent).toContain(labels.saved)
    expect(
      view.getByRole('heading', {
        name: locale.first_run.guide.setup_complete,
      }),
    ).toBeTruthy()
  },
)

test('the setup menu moves from the title row to the phone header without duplicating the title', async () => {
  const query = '(width < 40rem)'
  const media = window.matchMedia.bind(window)
  const phone = media(query)
  const matches = vi.spyOn(phone, 'matches', 'get').mockReturnValue(false)
  const viewport = vi
    .spyOn(window, 'matchMedia')
    .mockImplementation((value) => (value === query ? phone : media(value)))
  try {
    const vault = VaultStateTestFixture.create()
    vault.translations = JSON.stringify(en)
    vault.isInitializing = false
    const context = new Map([[WelcomeHeader, new WelcomeHeader()]])
    render(AppHeader, {
      context,
      props: {
        vault,
        colorMode: ColorMode.Light,
        shellWidth: '',
        legalPageOpen: false,
        logsPage: false,
        extensionConnectRoute: false,
        workspaceAvailable: false,
        onNavigateHome: vi.fn(),
        onToggleColorMode: vi.fn(),
      },
    })
    const view = render(ReceiverSetupGuide, {
      context,
      props: { vault, stage: ReceiverStage.Connect },
    })
    const title = () =>
      expectDiagramTitle(view.getByTestId('setup-diagram'), en.first_run.title)
    const desktopMenu = view.getByTestId('keyring-more-options')
    expect(title().closest('.welcome-title-row')?.contains(desktopMenu)).toBe(
      true,
    )
    expect(title().contains(desktopMenu)).toBe(false)
    expect(view.queryByTestId('header-mobile-tools-btn')).toBeFalsy()
    matches.mockReturnValue(true)
    phone.dispatchEvent(new Event('change'))
    const trigger = await view.findByTestId('header-mobile-tools-btn')
    expect(view.queryByTestId('keyring-more-options')).toBeFalsy()
    expect(title().closest('.welcome-title-row')?.contains(trigger)).toBe(false)
    await fireEvent.click(trigger)
    expect(view.getByTestId('header-mobile-tools')).toBeTruthy()
    matches.mockReturnValue(false)
    phone.dispatchEvent(new Event('change'))
    await waitFor(() =>
      expect(view.queryByTestId('header-mobile-tools')).toBeFalsy(),
    )
    expect(
      title()
        .closest('.welcome-title-row')
        ?.contains(view.getByTestId('keyring-more-options')),
    ).toBe(true)
  } finally {
    viewport.mockRestore()
    matches.mockRestore()
  }
})
