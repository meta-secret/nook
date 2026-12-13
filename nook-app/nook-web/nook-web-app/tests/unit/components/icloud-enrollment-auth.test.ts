import { cleanup, fireEvent, render, waitFor } from '@testing-library/svelte'
import type { ComponentProps } from 'svelte'
import { err } from 'neverthrow'
import { afterEach, describe, expect, test, vi } from 'vitest'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { EnrollmentCloudAccess } from '$lib/components/join/enrollment-presentation'
import { ProviderSetupKinds } from '$lib/vault/provider-setup-kinds'
import { VaultStateTestFixture } from '../vault-state-test-fixture'

const releaseICloudSignIn = vi.hoisted(() => vi.fn())
const prepareICloudSignInControl = vi.hoisted(() => vi.fn())

vi.mock('$lib/auth/icloud/oauth', () => ({
  iCloudOAuthSession: { prepareICloudSignInControl, releaseICloudSignIn },
}))

import ICloudEnrollmentAuth from '$lib/components/login/ICloudEnrollmentAuth.svelte'
import EnrollmentGrantAccess from '$lib/components/join/EnrollmentGrantAccess.svelte'

afterEach(() => {
  cleanup()
  vi.clearAllMocks()
})

describe('iCloud sign-in for an invite kept in iCloud', () => {
  test('prepares the sign-in when shown, says why it failed, and tries again', async () => {
    const failure = new OAuthFailure(OAuthFailureKind.CloudKitAuthentication)
    prepareICloudSignInControl.mockResolvedValue(err(failure))
    const vault = VaultStateTestFixture.create()
    vi.spyOn(vault, 't').mockImplementation(
      (request) =>
        `translated:${typeof request === 'string' ? request : request.key}`,
    )
    const view = render(ICloudEnrollmentAuth, { vault })

    await waitFor(() => {
      expect(
        view.getByText(`translated:${failure.translationKey}`),
      ).toBeTruthy()
    })
    await fireEvent.click(view.getByTestId('enrollment-icloud-auth-retry'))
    await waitFor(() => {
      expect(prepareICloudSignInControl).toHaveBeenCalledTimes(2)
    })
  })

  test('the join screen asks for iCloud only once the invite needs it', async () => {
    const failure = new OAuthFailure(OAuthFailureKind.CloudKitAuthentication)
    prepareICloudSignInControl.mockResolvedValue(err(failure))
    const vault = VaultStateTestFixture.create()
    const props: ComponentProps<typeof EnrollmentGrantAccess> = {
      vault,
      clouds: [
        { kind: ProviderSetupKinds.S3, access: EnrollmentCloudAccess.Included },
      ],
      onContinue: vi.fn(),
    }
    const view = render(EnrollmentGrantAccess, props)

    expect(view.queryAllByTestId('enrollment-icloud-auth')).toHaveLength(0)
    expect(prepareICloudSignInControl).not.toHaveBeenCalled()

    await view.rerender({
      ...props,
      clouds: [
        {
          kind: ProviderSetupKinds.ICLOUD,
          access: EnrollmentCloudAccess.Shared,
          account: 'joiner@example.com',
        },
      ],
    })
    await waitFor(() => {
      expect(view.getAllByTestId('enrollment-icloud-auth')).toHaveLength(1)
    })
    view.unmount()
    expect(releaseICloudSignIn).toHaveBeenCalledOnce()
  })
})
