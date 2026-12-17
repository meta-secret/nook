import { render, within } from '@testing-library/svelte'
import { expect, test } from 'vitest'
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
    expect(
      view.getByRole('heading', { level: 1, name: locale.first_run.returning }),
    ).toBeTruthy()
    const labels = locale.receiver
    const current = () => {
      const diagram = view.getByTestId('setup-diagram')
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
    expect(view.getByRole('heading', { name: labels.unavailable })).toBeTruthy()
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
