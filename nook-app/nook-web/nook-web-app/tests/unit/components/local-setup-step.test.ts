import { expect, test } from 'vitest'
import {
  LocalSetupStep,
  localSetupPosition,
} from '$lib/components/login/local-setup-step'

test('local setup is two steps: protect this device, then keep the vault', () => {
  expect(
    [
      LocalSetupStep.Protect,
      LocalSetupStep.Storage,
      LocalSetupStep.Vault,
      LocalSetupStep.Ready,
    ].map(localSetupPosition),
  ).toEqual([
    { current: 1, completedThrough: 0 },
    { current: 2, completedThrough: 1 },
    { current: 2, completedThrough: 1 },
    { current: 2, completedThrough: 2 },
  ])
})
