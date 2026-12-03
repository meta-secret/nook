import { render } from '@testing-library/svelte'
import { expect, test } from 'vitest'
import EnrollmentQrCode from '$lib/components/EnrollmentQrCode.svelte'
import enLocale from '../../../../../nook-platform/nook-app-common/locales/en.json' with { type: 'json' }

test('switches between a Sentinel QR and the copy fallback as the payload changes', async () => {
  const props = {
    enrollmentLink: 'https://nook.example/app/#sentinel-onboard=first',
    loadingLabel: enLocale.login.sentinel_genesis_qr_loading,
    fallbackLabel: enLocale.login.sentinel_qr_too_long,
    dense: true,
  }
  const view = render(EnrollmentQrCode, props)
  expect(view.getByRole('img').querySelectorAll('svg')).toHaveLength(1)

  await view.rerender({ ...props, enrollmentLink: 'a'.repeat(2954) })
  expect(view.queryByRole('img')).toBeFalsy()
  expect(view.getByRole('status').textContent).toBe(props.fallbackLabel)

  await view.rerender({ ...props, enrollmentLink: 'second' })
  expect(view.queryByRole('status')).toBeFalsy()
  expect(view.getByRole('img').querySelectorAll('svg')).toHaveLength(1)
})
