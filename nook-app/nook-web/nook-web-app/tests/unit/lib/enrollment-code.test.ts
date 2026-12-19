import { NookFailureFixture } from '../nook-failure-fixture'
import { describe, expect, test } from 'vitest'
import { enrollmentBrowser, EnrollmentLocationKind } from '$lib/enrollment/code'
import {
  default as initNookWasm,
  decrypt_enrollment_payload,
  normalize_enrollment_code,
  peek_enrollment_entry_id,
  VaultApplication,
} from '$app-wasm'

await initNookWasm()

// Codes are sealed inside WASM when a keyring issues an invite; the
// round trip is covered by the nook-auth2 enrollment tests. A raw base64url
// value is enough to exercise the link helpers.
const RAW_CODE = 'eyJlbnRyeV9pZCI6ImVudHJ5LTEifQ'

describe('private Drive join address', () => {
  const simple = {
    appKind: VaultApplication.Simple,
    configuredUrl: 'https://unused.example',
    servingOrigin: 'https://simple.nokey.sh',
    pathname: '/identity/devices/add',
    basePath: '.',
  }
  const unified = {
    ...simple,
    appKind: VaultApplication.UnifiedDevelopment,
    configuredUrl: 'https://preview.example/app/',
    basePath: '',
  }

  test('links to the plain receiver on the serving Simple deployment', () => {
    expect(enrollmentBrowser.joinAddress(simple)).toBe(
      'https://simple.nokey.sh/join',
    )
    expect(
      enrollmentBrowser.joinAddress({
        ...simple,
        pathname: '/releases/v3.2.1/identity/devices/add',
      }),
    ).toBe('https://simple.nokey.sh/releases/v3.2.1/join')
  })

  test('uses the unified deployment root without carrying app or invite state', () => {
    expect(enrollmentBrowser.joinAddress(unified)).toBe(
      'https://preview.example/join',
    )
    expect(
      enrollmentBrowser.joinAddress({
        ...unified,
        configuredUrl: '',
        servingOrigin: 'https://dev.example',
        basePath: '/preview',
      }),
    ).toBe('https://dev.example/preview/join')
  })

  test.each([
    'https://localhost:5173',
    'https://dev.localhost.',
    'https://127.1',
    'https://[::1]',
    'http://simple.nokey.sh',
    'https://user@host.example',
    'https://host.example/?enroll=private',
    'https://host.example/#enroll=private',
    'invalid',
  ])('does not share an unusable or unsafe address (%s)', (url) => {
    expect(
      enrollmentBrowser.joinAddress({ ...unified, servingOrigin: url }),
    ).toBe(false)
    expect(
      enrollmentBrowser.joinAddress({ ...unified, configuredUrl: url }),
    ).toBe(false)
  })

  test('does not advertise the Simple receiver from Sentinel', () => {
    expect(
      enrollmentBrowser.joinAddress({
        ...simple,
        appKind: VaultApplication.Sentinel,
      }),
    ).toBe(false)
  })
})

describe('enrollment-code links', () => {
  test.each([
    '#enroll=%E0%A4',
    '#enroll=',
    '?enroll=',
    '?enroll=discarded#enroll=%',
  ])(
    'consumes invalid invitations and scrubs them from browser history (%s)',
    (location) => {
      window.history.replaceState({}, '', '/app/' + location)
      expect(enrollmentBrowser.consumeEnrollmentFromLocation()).toEqual({
        kind: EnrollmentLocationKind.Consumed,
        payload: '',
      })
      expect(
        window.location.pathname +
          window.location.search +
          window.location.hash,
      ).toBe('/app/')
      expect(enrollmentBrowser.consumeEnrollmentFromLocation().kind).toBe(
        EnrollmentLocationKind.Absent,
      )
    },
  )

  test('isolated applications generate links at their own root', () => {
    expect(
      enrollmentBrowser.enrollmentAppRootUrl({
        siteRoot: 'https://simple.nokey.sh',
        appKind: VaultApplication.Simple,
      }),
    ).toBe('https://simple.nokey.sh/')
    expect(
      enrollmentBrowser.enrollmentAppRootUrl({
        siteRoot: 'https://sentinel.nokey.sh/',
        appKind: VaultApplication.Sentinel,
      }),
    ).toBe('https://sentinel.nokey.sh/')
  })

  test('isolated applications build links from the origin serving the page', () => {
    const configuredUrl = 'https://simple.nokey.sh'
    const alias = enrollmentBrowser.enrollmentSiteRoot({
      appKind: VaultApplication.Simple,
      configuredUrl,
      servingOrigin: 'https://simple.meta-secret.io',
      pathname: '/vault',
      basePath: '.',
    })
    expect(alias).toBe('https://simple.meta-secret.io')
    expect(
      enrollmentBrowser.enrollmentAppRootUrl({
        siteRoot: alias,
        appKind: VaultApplication.Simple,
      }),
    ).toBe('https://simple.meta-secret.io/')
    expect(
      enrollmentBrowser.enrollmentSiteRoot({
        appKind: VaultApplication.Sentinel,
        configuredUrl: 'https://sentinel.nokey.sh',
        servingOrigin: 'https://sentinel.dev.nokey.sh',
        pathname: '/identity/devices/add',
        basePath: '.',
      }),
    ).toBe('https://sentinel.dev.nokey.sh')
  })

  test('an invitation from an archived release opens that release on the same origin', () => {
    const siteRoot = enrollmentBrowser.enrollmentSiteRoot({
      appKind: VaultApplication.Simple,
      configuredUrl: 'https://simple.nokey.sh',
      servingOrigin: 'https://simple.nokey.sh',
      pathname: '/releases/v3.2.1/identity/devices/add',
      basePath: '.',
    })
    const baseUrl = enrollmentBrowser.enrollmentAppRootUrl({
      siteRoot,
      appKind: VaultApplication.Simple,
    })
    const link = enrollmentBrowser.buildEnrollmentLink({
      baseUrl,
      code: RAW_CODE,
    })
    expect(new URL(link).pathname).toBe('/releases/v3.2.1/')
  })

  test('the unified development application keeps its configured URL and /app route', () => {
    const siteRoot = enrollmentBrowser.enrollmentSiteRoot({
      appKind: VaultApplication.UnifiedDevelopment,
      configuredUrl: 'https://nokey.sh',
      servingOrigin: 'https://pr-1.nook-1n8.pages.dev',
      pathname: '/app/identities',
      basePath: '',
    })
    expect(siteRoot).toBe('https://nokey.sh')
    expect(
      enrollmentBrowser.enrollmentAppRootUrl({
        siteRoot,
        appKind: VaultApplication.UnifiedDevelopment,
      }),
    ).toBe('https://nokey.sh/app/')
    expect(
      enrollmentBrowser.enrollmentSiteRoot({
        appKind: VaultApplication.UnifiedDevelopment,
        configuredUrl: '',
        servingOrigin: 'https://localhost:5173',
        pathname: '/app/identities',
        basePath: '/app',
      }),
    ).toBe('https://localhost:5173/app')
  })

  test('the unified development application keeps its /app route', () => {
    expect(
      enrollmentBrowser.enrollmentAppRootUrl({
        siteRoot: 'https://nokey.sh',
        appKind: VaultApplication.UnifiedDevelopment,
      }),
    ).toBe('https://nokey.sh/app/')
  })

  test('buildEnrollmentLink wraps the raw code in a hash URL', () => {
    expect(
      enrollmentBrowser.buildEnrollmentLink({
        code: RAW_CODE,
        baseUrl: 'https://nook.example',
      }),
    ).toBe(`https://nook.example/#enroll=${encodeURIComponent(RAW_CODE)}`)
  })

  test('normalize_enrollment_code accepts raw base64url codes', () => {
    expect(normalize_enrollment_code(RAW_CODE)).toBe(RAW_CODE)
  })

  test('normalize_enrollment_code extracts codes from hash links', () => {
    const link = enrollmentBrowser.buildEnrollmentLink({
      code: RAW_CODE,
      baseUrl: 'https://nook.example',
    })
    expect(normalize_enrollment_code(link)).toBe(RAW_CODE)
  })
})

describe('enrollment payloads', () => {
  test('rejects malformed codes', () => {
    const malformed = btoa(JSON.stringify({ provider: { type: 'local' } }))
      .replace(/\+/g, '-')
      .replace(/\//g, '_')
      .replace(/=+$/, '')
    expect(() => decrypt_enrollment_payload(malformed, 'pw')).toThrow(
      expect.objectContaining(
        NookFailureFixture.matching({
          kind: 'vault',
          detail: { kind: 'enrollment', detail: 'invalidCode' },
        }),
      ),
    )
    expect(() => peek_enrollment_entry_id(malformed)).toThrow()
  })
})
