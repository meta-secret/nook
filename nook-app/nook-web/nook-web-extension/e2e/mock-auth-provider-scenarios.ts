import { expect, test } from '@playwright/test'

import {
  launchPairedPinExtension,
  saveVaultLogin,
} from './helpers/paired-pin-extension'
import { startMockAuthServer } from './mock-auth'
import {
  AirbnbAuthControl,
  AirbnbAuthIdentityMatch,
  AirbnbAuthInteractionState,
} from './mock-auth/src/lib/airbnb-auth-flow'
import {
  BookingAuthControl,
  BookingAuthEmailMatch,
  BookingAuthInteractionState,
  BookingAuthPrimaryActivationState,
} from './mock-auth/src/lib/booking-auth-flow'
import {
  TeslaAuthControl,
  TeslaAuthEmailMatch,
  TeslaAuthPasswordMatch,
  TeslaAuthPrimaryActivationState,
} from './mock-auth/src/lib/tesla-auth-flow'

enum SubmissionEvidencePollKind {
  Absent = 'absent',
  Present = 'present',
}

type SubmissionEvidencePollState =
  | { readonly kind: SubmissionEvidencePollKind.Absent }
  | {
      readonly kind: SubmissionEvidencePollKind.Present
      readonly value: string
    }

type SubmissionEvidencePollRequest = {
  readonly key: string
  readonly absentKind: SubmissionEvidencePollKind.Absent
  readonly presentKind: SubmissionEvidencePollKind.Present
}

export class MockAuthProviderScenarios {
  static register(): void {
    this.registerAmazon()
    this.registerLinkedIn()
    this.registerNetflix()
    this.registerBooking()
    this.registerTesla()
    this.registerAirbnb()
  }

  private static registerAmazon(): void {
    test('fills Amazon identifier', async ({ browserName }, testInfo) => {
      test.skip(
        browserName !== 'chromium',
        'Chrome extensions require Chromium',
      )
      const mockAuth = await startMockAuthServer()
      const paired = await launchPairedPinExtension(testInfo, {
        vaultName: 'Mock Amazon auth vault',
      })
      try {
        await saveVaultLogin(
          paired.vaultPage,
          'https://www.amazon.com',
          'alice@nook.test',
          'extension-fill-password',
        )
        const page = await paired.context.newPage()
        let interceptedAmazonRequestCount = 0
        await page.route('https://www.amazon.com/**', async (route) => {
          interceptedAmazonRequestCount += 1
          const requestedUrl = new URL(route.request().url())
          const localResponse = await page.request.get(
            `${mockAuth.origin}${requestedUrl.pathname}${requestedUrl.search}`,
          )
          await route.fulfill({ response: localResponse })
        })
        const amazonUrl =
          'https://www.amazon.com/ap/signin?openid.return_to=https%3A%2F%2Fwww.amazon.com%2F%3Fref_%3Dnav_ya_signin&openid.identity=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0%2Fidentifier_select&openid.assoc_handle=usflex&openid.mode=checkid_setup&openid.claimed_id=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0%2Fidentifier_select&openid.ns=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0'
        await page.goto(amazonUrl)
        expect(interceptedAmazonRequestCount).toBeGreaterThan(0)
        await expect(page).toHaveURL(amazonUrl)
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'amazon-identifier',
        )
        const form = page.locator('#ap_login_form')
        await expect(form).toHaveAttribute('name', 'signIn')
        await expect(form).toHaveAttribute('method', 'post')
        await expect(form).toHaveAttribute(
          'action',
          '/ax/claim?openid.ns=http%3A%2F%2Fspecs.openid.net%2Fauth%2F2.0&openid.return_to=https%3A%2F%2Fwww.amazon.com%2F%3Fref_%3Dnav_ya_signin&policy_handle=Retail-Checkout&openid.mode=checkid_setup&openid.assoc_handle=usflex&arb=mock-arb',
        )
        const email = form.locator('#ap_email_login')
        await expect(email).toHaveAttribute('name', 'email')
        await expect(email).toHaveAttribute('type', 'text')
        await expect(email).toHaveAttribute('autocomplete', 'webauthn')
        await expect(email).toHaveAttribute('inputmode', 'email')
        await expect(email).toHaveAttribute(
          'aria-label',
          'Enter mobile number or email',
        )
        await expect(email).toHaveValue('')
        const hiddenPassword = form.locator('#auth-credential-autofill-hint')
        await expect(hiddenPassword).toHaveClass(/\baok-hidden\b/u)
        await expect(hiddenPassword).toBeHidden()
        await expect(hiddenPassword).toHaveValue('')
        expect(
          await hiddenPassword.evaluate((field) => ({
            display: getComputedStyle(field).display,
            height: field.getBoundingClientRect().height,
            visibility: getComputedStyle(field).visibility,
            width: field.getBoundingClientRect().width,
          })),
        ).toEqual({
          display: 'none',
          height: 0,
          visibility: 'visible',
          width: 0,
        })
        await expect(form.locator('input[type="hidden"]')).toHaveCount(19)
        const backdetect = page.locator('form[name="ue_backdetect"]')
        await expect(backdetect).toHaveCount(1)
        await expect(backdetect.locator('input[name="ue_back"]')).toHaveValue(
          '2',
        )
        const continueButton = form.getByRole('button', { name: 'Continue' })
        await expect(continueButton).toHaveAttribute('type', 'submit')
        await expect(continueButton).toHaveAttribute(
          'aria-labelledby',
          'continue-announce',
        )
        await expect(continueButton).toHaveValue('')
        await expect(
          page.getByText('Create a free business account'),
        ).toBeVisible()
        await expect(page.getByRole('link', { name: 'Help' })).toBeVisible()
        await expect(
          page.getByRole('link', { name: 'Conditions of Use' }),
        ).toBeVisible()
        await expect(
          page.getByRole('link', { name: 'Privacy Notice' }),
        ).toBeVisible()
        const widget = page.locator('#nook-auth-widget')
        await expect(widget.getByText('Ready to sign in')).toBeVisible()
        await expect(
          widget.getByRole('button', { name: /passkey/i }),
        ).toHaveCount(0)
        await widget.getByRole('button', { name: 'Sign in' }).click()
        await expect(page.getByTestId('mock-auth-success')).toHaveText(
          'Authentication complete',
          { timeout: 20_000 },
        )
        await expect
          .poll(() =>
            page.evaluate(
              (key) => sessionStorage.getItem(key) || '',
              'amazon-submission-evidence',
            ),
          )
          .toBe(
            JSON.stringify({
              submittedControl: 'Continue',
              emailMatched: true,
              hiddenPasswordUntouched: true,
              metadataUntouched: true,
              backdetectFormsUntouched: true,
              alternativesUntouched: true,
            }),
          )
        expect(interceptedAmazonRequestCount).toBeGreaterThan(1)
        await page.close()
      } finally {
        await paired.context.close()
        await mockAuth.close()
      }
    })
  }

  private static registerLinkedIn(): void {
    test('fills LinkedIn form-less credentials', async ({
      browserName,
    }, testInfo) => {
      test.skip(
        browserName !== 'chromium',
        'Chrome extensions require Chromium',
      )
      const mockAuth = await startMockAuthServer()
      const paired = await launchPairedPinExtension(testInfo, {
        vaultName: 'Mock LinkedIn auth vault',
      })
      try {
        await saveVaultLogin(
          paired.vaultPage,
          'https://www.linkedin.com',
          'alice@nook.test',
          'extension-fill-password',
        )
        const page = await paired.context.newPage()
        let interceptedLinkedInRequestCount = 0
        await page.route('https://www.linkedin.com/**', async (route) => {
          interceptedLinkedInRequestCount += 1
          const requestedUrl = new URL(route.request().url())
          const localResponse = await page.request.get(
            `${mockAuth.origin}${requestedUrl.pathname}${requestedUrl.search}`,
          )
          await route.fulfill({ response: localResponse })
        })
        await page.goto(
          'https://www.linkedin.com/login/?trk=guest_homepage-basic_nav-header-signin',
        )
        expect(interceptedLinkedInRequestCount).toBeGreaterThan(0)
        await expect(page).toHaveURL(
          'https://www.linkedin.com/login/?trk=guest_homepage-basic_nav-header-signin',
        )
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'linkedin-combined',
        )
        await expect(page.locator('form')).toHaveCount(0)
        const active = page.getByTestId('linkedin-active-surface')
        const username = active.getByLabel('Email or phone', { exact: true })
        const password = active.getByLabel('Password', { exact: true })
        await expect(username).toHaveAttribute('type', 'email')
        await expect(username).toHaveAttribute(
          'autocomplete',
          'username webauthn',
        )
        await expect(password).toHaveAttribute('type', 'password')
        await expect(password).toHaveAttribute(
          'autocomplete',
          'current-password',
        )
        expect(
          await active
            .locator('input[type="email"], input[type="password"]')
            .evaluateAll((fields) =>
              fields.every(
                (field) =>
                  field.hasAttribute('id') && !field.hasAttribute('name'),
              ),
            ),
        ).toBe(true)
        await expect(
          active.getByRole('button', { name: 'Sign in', exact: true }),
        ).toHaveAttribute('type', 'button')
        await expect(
          active.getByRole('button', { name: 'Show password', exact: true }),
        ).toBeVisible()
        await expect(active.getByLabel('Keep me signed in')).toBeChecked()
        await expect(
          page.getByRole('link', { name: 'Forgot password?' }),
        ).toBeVisible()
        await expect(
          page.getByRole('button', {
            name: 'Sign in with Apple',
            exact: true,
          }),
        ).toBeVisible()
        await expect(page.getByRole('link', { name: 'Join now' })).toBeVisible()
        await expect(
          page.getByRole('navigation', { name: 'Legal and help' }),
        ).toBeVisible()
        await expect(page.getByLabel('Language')).toBeVisible()
        const duplicate = page.getByTestId('linkedin-responsive-duplicate')
        await expect(duplicate).toBeHidden()
        await expect(duplicate.locator('input')).toHaveCount(3)
        await expect(duplicate.locator('input[type="email"]')).toHaveAttribute(
          'autocomplete',
          'username',
        )
        await expect(duplicate.locator('input[type="checkbox"]')).toBeChecked()
        expect(
          await duplicate
            .locator('input')
            .evaluateAll((fields) =>
              fields.map((field) =>
                field instanceof HTMLInputElement ? field.value : '',
              ),
            ),
        ).toEqual(['', '', 'on'])

        const widget = page.locator('#nook-auth-widget')
        await expect(widget.getByText('Ready to sign in')).toBeVisible()
        await widget.getByRole('button', { name: 'Sign in' }).click()
        await expect(page.getByTestId('mock-auth-success')).toHaveText(
          'Authentication complete',
          { timeout: 20_000 },
        )
        await expect
          .poll(() =>
            page.evaluate(
              (key) => sessionStorage.getItem(key) || '',
              'linkedin-submission-evidence',
            ),
          )
          .toBe(
            JSON.stringify({
              visibleCredentialsMatched: true,
              hiddenCredentialsMirrored: true,
              signInActivated: true,
              hiddenSignInUntouched: true,
              alternativesUntouched: true,
              keepSignedInUnchanged: true,
            }),
          )
        expect(interceptedLinkedInRequestCount).toBeGreaterThan(1)
        await page.close()
      } finally {
        await paired.context.close()
        await mockAuth.close()
      }
    })
  }

  private static registerNetflix(): void {
    test('fills Netflix identifier and submits only Continue', async ({
      browserName,
    }, testInfo) => {
      test.skip(
        browserName !== 'chromium',
        'Chrome extensions require Chromium',
      )
      const mockAuth = await startMockAuthServer()
      const paired = await launchPairedPinExtension(testInfo, {
        vaultName: 'Mock Netflix auth vault',
      })
      try {
        await saveVaultLogin(
          paired.vaultPage,
          'https://www.netflix.com',
          'alice@nook.test',
          'extension-fill-password',
        )
        const page = await paired.context.newPage()
        let interceptedNetflixRequestCount = 0
        await page.route('https://www.netflix.com/**', async (route) => {
          interceptedNetflixRequestCount += 1
          const requestedUrl = new URL(route.request().url())
          const localResponse = await page.request.get(
            `${mockAuth.origin}${requestedUrl.pathname}${requestedUrl.search}`,
          )
          await route.fulfill({ response: localResponse })
        })
        await page.goto('https://www.netflix.com/login?serverState=fixture')
        expect(interceptedNetflixRequestCount).toBeGreaterThan(0)
        await expect(page).toHaveURL(
          'https://www.netflix.com/login?serverState=fixture',
        )
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'netflix-identifier',
        )

        const form = page.getByTestId('netflix-login-form')
        expect(
          await form.evaluate((element) => ({
            actionAttributePresent: element.hasAttribute('action'),
            methodAttribute: element.getAttribute('method'),
            resolvedAction:
              element instanceof HTMLFormElement ? element.action : '',
          })),
        ).toEqual({
          actionAttributePresent: false,
          methodAttribute: 'post',
          resolvedAction: 'https://www.netflix.com/login?serverState=fixture',
        })
        const username = form.locator('[name="userLoginId"]')
        const password = form.locator('[name="password"]')
        await expect(form.locator('input')).toHaveCount(2)
        await expect(username).toBeVisible()
        await expect(
          page.getByTestId('netflix-hidden-password-container'),
        ).toHaveAttribute('style', /height:\s*0/u)
        expect(
          await page
            .getByTestId('netflix-hidden-password-container')
            .evaluate((element) => ({
              height: element.getBoundingClientRect().height,
              overflow: getComputedStyle(element).overflow,
            })),
        ).toEqual({ height: 0, overflow: 'hidden' })
        await expect(password).toHaveValue('')
        await expect(username).toHaveAttribute('type', 'text')
        await expect(username).toHaveAttribute('autocomplete', 'email')
        await expect(username).toHaveAttribute('data-uia', 'field-userLoginId')
        await expect(password).toHaveAttribute('type', 'password')
        await expect(password).toHaveAttribute('autocomplete', 'password')
        await expect(password).toHaveAttribute('data-uia', 'field-password')
        await expect(
          form.getByRole('button', { name: 'Continue' }),
        ).toHaveAttribute('type', 'submit')
        await expect(
          form.getByRole('button', { name: 'Get Help' }),
        ).toHaveAttribute('type', 'button')
        await expect(
          page.getByRole('heading', { name: 'Enter your info to sign in' }),
        ).toBeVisible()
        await expect(
          page.getByRole('heading', {
            name: 'Or get started with a new account.',
          }),
        ).toBeVisible()
        await expect(
          page.getByTestId('netflix-recaptcha-disclosure'),
        ).toBeVisible()
        await expect(
          page.getByTestId('netflix-invisible-recaptcha'),
        ).toBeHidden()
        await expect(
          page.getByRole('link', { name: 'Questions? Contact us.' }),
        ).toBeVisible()
        await expect(page.getByLabel('Language')).toBeVisible()

        const widget = page.locator('#nook-auth-widget')
        await expect(widget.getByText('Ready to sign in')).toBeVisible()
        await widget.getByRole('button', { name: 'Sign in' }).click()
        await expect(page.getByTestId('mock-auth-success')).toHaveText(
          'Authentication complete',
          { timeout: 20_000 },
        )
        await expect
          .poll(() =>
            page.evaluate(
              (key) => sessionStorage.getItem(key) || '',
              'netflix-submission-evidence',
            ),
          )
          .toBe(
            JSON.stringify({
              submittedControl: 'Continue',
              identifierMatched: true,
              hiddenPasswordUntouched: true,
              postWithoutAction: true,
              auxiliaryControlsUntouched: true,
            }),
          )
        expect(interceptedNetflixRequestCount).toBeGreaterThan(1)
        await page.close()
      } finally {
        await paired.context.close()
        await mockAuth.close()
      }
    })
  }

  private static registerBooking(): void {
    test('fills Booking.com email and activates only Continue with email', async ({
      browserName,
    }, testInfo) => {
      test.skip(
        browserName !== 'chromium',
        'Chrome extensions require Chromium',
      )
      const mockAuth = await startMockAuthServer()
      const paired = await launchPairedPinExtension(testInfo, {
        vaultName: 'Mock Booking.com auth vault',
      })
      try {
        const bookingSignInUrl = `https://account.booking.com/sign-in?op_token=${'a'.repeat(700)}`
        await saveVaultLogin(
          paired.vaultPage,
          'https://account.booking.com',
          'alice@nook.test',
          'extension-fill-password',
        )
        const page = await paired.context.newPage()
        let interceptedBookingRequestCount = 0
        await page.route('https://account.booking.com/**', async (route) => {
          interceptedBookingRequestCount += 1
          const requestedUrl = new URL(route.request().url())
          const localResponse = await page.request.get(
            `${mockAuth.origin}${requestedUrl.pathname}${requestedUrl.search}`,
          )
          await route.fulfill({ response: localResponse })
        })
        await page.goto(bookingSignInUrl)
        expect(interceptedBookingRequestCount).toBeGreaterThan(0)
        await expect(page).toHaveURL(bookingSignInUrl)
        await expect(page).toHaveTitle(
          'Sign in or create an account | Booking.com',
        )
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'booking-email-first',
        )

        const surface = page.getByTestId('booking-email-surface')
        const form = page.getByTestId('booking-auth-form')
        const email = surface.getByLabel('Email address')
        const primary = surface.getByRole('button', {
          name: 'Continue with email',
        })
        await expect(page.locator('form')).toHaveCount(1)
        await expect(form).not.toHaveAttribute('method')
        await expect(form).not.toHaveAttribute('action')
        await expect(form).toHaveAttribute('class', 'nw-signin')
        await expect(form).toHaveAttribute('novalidate', '')
        await expect(form).toHaveJSProperty('method', 'get')
        await expect(form).toHaveJSProperty('action', bookingSignInUrl)
        await expect(form.locator('input')).toHaveCount(2)
        await expect(surface.locator('input')).toHaveCount(1)
        const hiddenPassword = form.locator('#hidden-password')
        await expect(hiddenPassword).toHaveAttribute('name', 'password')
        await expect(hiddenPassword).toHaveAttribute('type', 'password')
        await expect(hiddenPassword).toHaveAttribute(
          'autocomplete',
          'current-password',
        )
        await expect(hiddenPassword).toHaveAttribute('aria-hidden', 'true')
        await expect(hiddenPassword).toHaveAttribute('tabindex', '-1')
        await expect(
          page.getByTestId('booking-hidden-password-container'),
        ).toHaveCSS('height', '0px')
        await expect(
          page.getByTestId('booking-hidden-password-container'),
        ).toHaveCSS('overflow', 'hidden')
        await expect(email).toHaveAttribute('id', 'username')
        await expect(email).toHaveAttribute('name', 'username')
        await expect(email).toHaveAttribute('type', 'email')
        await expect(email).toHaveAttribute('autocomplete', 'username webauthn')
        await expect(email).toHaveAttribute(
          'placeholder',
          'Enter your email address',
        )
        await expect(primary).toHaveAttribute('type', 'submit')
        await expect(primary).not.toHaveAttribute('formaction')
        await expect(form.locator('button[type="submit"]')).toHaveCount(1)
        await expect(email).toHaveValue('')
        await expect(hiddenPassword).toHaveValue('')
        for (const [name, href] of [
          [
            'Sign in with Google',
            '/social/consent/google?op_token=fixture&as_token=fixture',
          ],
          [
            'Sign in with Apple',
            '/social/consent/apple?op_token=fixture&as_token=fixture',
          ],
          [
            'Sign in with Facebook',
            '/social/consent/facebook?op_token=fixture&as_token=fixture',
          ],
        ] as const) {
          await expect(page.getByRole('link', { name })).toHaveAttribute(
            'href',
            href,
          )
          await expect(form.getByRole('link', { name })).toHaveCount(1)
        }
        await expect(
          page.getByRole('link', { name: 'Recover your account' }),
        ).toHaveAttribute('href', '/sign-in/recovery?op_token=fixture')
        await expect(
          form.getByRole('link', { name: 'Recover your account' }),
        ).toHaveCount(1)
        await expect(page.getByTestId('booking-disclosure')).toBeVisible()
        await expect(
          page.getByRole('button', { name: 'Select your language' }),
        ).toBeVisible()

        const widget = page.locator('#nook-auth-widget')
        await expect(widget.getByText('Ready to sign in')).toBeVisible()
        await widget.getByRole('button', { name: 'Sign in' }).click()
        await expect(page.getByTestId('mock-auth-success')).toHaveText(
          'Authentication complete',
          { timeout: 20_000 },
        )
        await expect
          .poll(() =>
            page.evaluate<
              SubmissionEvidencePollState,
              SubmissionEvidencePollRequest
            >(
              ({ key, absentKind, presentKind }) => {
                const value = sessionStorage.getItem(key)
                if (typeof value === 'string') {
                  return { kind: presentKind, value }
                }
                return { kind: absentKind }
              },
              {
                key: 'booking-submission-evidence',
                absentKind: SubmissionEvidencePollKind.Absent,
                presentKind: SubmissionEvidencePollKind.Present,
              },
            ),
          )
          .toEqual({
            kind: SubmissionEvidencePollKind.Present,
            value: JSON.stringify({
              submittedControl: BookingAuthControl.ContinueWithEmail,
              emailMatch: BookingAuthEmailMatch.Matched,
              hiddenPasswordUntouched: true,
              primaryActivation: BookingAuthPrimaryActivationState.Activated,
              googleInteraction: BookingAuthInteractionState.Untouched,
              appleInteraction: BookingAuthInteractionState.Untouched,
              facebookInteraction: BookingAuthInteractionState.Untouched,
              recoveryInteraction: BookingAuthInteractionState.Untouched,
              brandInteraction: BookingAuthInteractionState.Untouched,
              disclosureInteraction: BookingAuthInteractionState.Untouched,
              languageInteraction: BookingAuthInteractionState.Untouched,
            }),
          })
        expect(interceptedBookingRequestCount).toBeGreaterThan(1)
        await page.close()
      } finally {
        await paired.context.close()
        await mockAuth.close()
      }
    })
  }

  private static registerTesla(): void {
    test('fills Tesla Email and Password through both native controls', async ({
      browserName,
    }, testInfo) => {
      test.skip(
        browserName !== 'chromium',
        'Chrome extensions require Chromium',
      )
      const mockAuth = await startMockAuthServer()
      const paired = await launchPairedPinExtension(testInfo, {
        vaultName: 'Mock Tesla auth vault',
      })
      try {
        await saveVaultLogin(
          paired.vaultPage,
          'https://auth.tesla.com',
          'alice@nook.test',
          'extension-fill-password',
        )
        const page = await paired.context.newPage()
        let interceptedTeslaRequestCount = 0
        const forbiddenAuthenticationRequests: string[] = []
        page.on('request', (request) => {
          const url = request.url()
          if (
            /hcaptcha\.com|captcha|accounts\.google|appleid|facebook/u.test(url)
          ) {
            forbiddenAuthenticationRequests.push(url)
          }
        })
        await page.route('https://auth.tesla.com/**', async (route) => {
          interceptedTeslaRequestCount += 1
          const requestedUrl = new URL(route.request().url())
          const localResponse = await page.request.get(
            `${mockAuth.origin}${requestedUrl.pathname}${requestedUrl.search}`,
          )
          await route.fulfill({ response: localResponse })
        })
        const teslaUrl =
          'https://auth.tesla.com/oauth2/v1/authorize?response_type=code&client_id=accounts&redirect_uri=https%3A%2F%2Faccounts.tesla.com%2Foauth2%2Fcallback&scope=offline_access+user+profile+ou_code+email&locale=en-US'
        await page.goto(teslaUrl)
        expect(interceptedTeslaRequestCount).toBeGreaterThan(0)
        await expect(page).toHaveURL(teslaUrl)
        await expect(page).toHaveTitle('Tesla Auth - Sign In')
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'tesla-email-first',
        )

        const form = page.getByTestId('tesla-auth-form')
        const email = form.locator('#identity')
        const next = form.getByRole('button', { name: 'Next' })
        await expect(page.locator('form')).toHaveCount(1)
        await expect(form).not.toHaveAttribute('method')
        await expect(form).not.toHaveAttribute('action')
        await expect(form).toHaveJSProperty('method', 'get')
        await expect(form).toHaveJSProperty('action', teslaUrl)
        await expect(form.locator('input')).toHaveCount(1)
        await expect(email).not.toHaveAttribute('type')
        await expect(email).toHaveJSProperty('type', 'text')
        await expect(email).toHaveAttribute('id', 'identity')
        await expect(email).toHaveAttribute('name', 'identity')
        await expect(email).toHaveAttribute('autocomplete', 'email webauthn')
        await expect(email).toHaveAttribute('autocapitalize', 'none')
        await expect(email).toHaveAttribute('autocorrect', 'off')
        await expect(email).toHaveAttribute('spellcheck', 'false')
        await expect(email).toHaveAttribute('dir', 'ltr')
        await expect(email).not.toHaveAttribute('aria-label')
        await expect(email).toHaveValue('')
        await expect(next).toHaveAttribute('type', 'submit')
        await expect(next).toHaveAttribute('aria-label', 'Next')
        await expect(next).not.toHaveAttribute('formaction')
        await expect(next).toBeDisabled()
        await expect(form.locator('button[type="submit"]')).toHaveCount(1)
        await expect(page.locator('input[type="password"]')).toHaveCount(0)
        await expect(page.getByText('Trouble Signing In?')).toBeVisible()
        await expect(
          page.getByRole('button', { name: 'Cancel' }),
        ).toHaveAttribute('type', 'button')
        await expect(
          page.getByRole('button', { name: 'Select Language' }),
        ).toBeVisible()
        await expect(
          page.getByRole('link', { name: 'Tesla home' }),
        ).toBeVisible()
        await expect(page.getByRole('link', { name: 'Privacy' })).toBeVisible()
        await expect(page.getByRole('link', { name: 'Contact' })).toBeVisible()
        await expect(page.getByText('hCaptcha')).toHaveCount(0)

        const widget = page.locator('#nook-auth-widget')
        await expect(widget.getByText('Ready to sign in')).toBeVisible()
        await widget.getByRole('button', { name: 'Sign in' }).click()
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'tesla-password-second',
        )
        await expect(page).toHaveURL(teslaUrl)
        const password = form.locator('#password')
        const signIn = form.getByRole('button', {
          name: 'Sign In',
          exact: true,
        })
        await expect(form.locator('input')).toHaveCount(1)
        await expect(password).toHaveAttribute('type', 'password')
        await expect(password).toHaveAttribute('name', 'password')
        await expect(password).toHaveAttribute(
          'autocomplete',
          'current-password',
        )
        await expect(password).toHaveValue('')
        await expect(signIn).toBeDisabled()
        await expect(page.getByText('Forgot password?')).toBeVisible()
        await expect(widget.getByText('Ready to sign in')).toBeVisible({
          timeout: 20_000,
        })
        await widget.getByRole('button', { name: 'Sign in' }).click()
        await expect(page.getByTestId('mock-auth-success')).toHaveText(
          'Authentication complete',
          { timeout: 20_000 },
        )
        await expect
          .poll(() =>
            page.evaluate<
              SubmissionEvidencePollState,
              SubmissionEvidencePollRequest
            >(
              ({ key, absentKind, presentKind }) => {
                const value = sessionStorage.getItem(key)
                if (typeof value === 'string') {
                  return { kind: presentKind, value }
                }
                return { kind: absentKind }
              },
              {
                key: 'tesla-submission-evidence',
                absentKind: SubmissionEvidencePollKind.Absent,
                presentKind: SubmissionEvidencePollKind.Present,
              },
            ),
          )
          .toEqual({
            kind: SubmissionEvidencePollKind.Present,
            value: JSON.stringify({
              identifierControl: TeslaAuthControl.Next,
              emailMatch: TeslaAuthEmailMatch.Matched,
              identifierActivation: TeslaAuthPrimaryActivationState.Activated,
              passwordControl: TeslaAuthControl.SignIn,
              passwordMatch: TeslaAuthPasswordMatch.Matched,
              passwordActivation: TeslaAuthPrimaryActivationState.Activated,
              auxiliaryControlsUntouched: true,
            }),
          })
        expect(interceptedTeslaRequestCount).toBeGreaterThan(1)
        expect(forbiddenAuthenticationRequests).toEqual([])
        await page.close()
      } finally {
        await paired.context.close()
        await mockAuth.close()
      }
    })
  }

  private static registerAirbnb(): void {
    test('fills Airbnb identity and activates only Continue', async ({
      browserName,
    }, testInfo) => {
      test.skip(
        browserName !== 'chromium',
        'Chrome extensions require Chromium',
      )
      const mockAuth = await startMockAuthServer()
      const paired = await launchPairedPinExtension(testInfo, {
        vaultName: 'Mock Airbnb auth vault',
      })
      try {
        await saveVaultLogin(
          paired.vaultPage,
          'https://www.airbnb.com',
          'alice@nook.test',
          'extension-fill-password',
        )
        const page = await paired.context.newPage()
        let interceptedAirbnbRequestCount = 0
        const forbiddenAuthenticationRequests: string[] = []
        page.on('request', (request) => {
          const url = request.url()
          if (/google|gstatic|apple(?:id)?\.|captcha/u.test(url)) {
            forbiddenAuthenticationRequests.push(url)
          }
        })
        await page.route('https://www.airbnb.com/**', async (route) => {
          interceptedAirbnbRequestCount += 1
          const requestedUrl = new URL(route.request().url())
          const localResponse = await page.request.get(
            `${mockAuth.origin}${requestedUrl.pathname}${requestedUrl.search}`,
          )
          await route.fulfill({ response: localResponse })
        })
        const airbnbUrl = 'https://www.airbnb.com/'
        await page.goto(airbnbUrl)
        expect(interceptedAirbnbRequestCount).toBeGreaterThan(0)
        await expect(page).toHaveURL(airbnbUrl)
        await expect(page.getByTestId('mock-auth-scenario')).toHaveText(
          'airbnb-identity-first',
        )

        const form = page.getByTestId('airbnb-auth-form')
        const identity = form.getByLabel('Phone number or email')
        const primary = form.getByRole('button', { name: 'Continue' })
        await expect(page.locator('form')).toHaveCount(2)
        await expect(form).not.toHaveAttribute('method')
        await expect(form).not.toHaveAttribute('action')
        await expect(form).toHaveJSProperty('method', 'get')
        await expect(form).toHaveJSProperty('action', airbnbUrl)
        await expect(form.locator('input')).toHaveCount(1)
        await expect(identity).toHaveAttribute('id', 'phone-or-email')
        await expect(identity).toHaveAttribute('type', 'text')
        await expect(identity).not.toHaveAttribute('name')
        await expect(identity).not.toHaveAttribute('aria-label')
        await expect(identity).toHaveAttribute('inputmode', 'email')
        await expect(identity).toHaveAttribute('autocomplete', 'tel-national')
        await expect(identity).toHaveValue('')
        await expect(primary).toHaveAttribute('type', 'submit')
        await expect(primary).toBeEnabled()
        await expect(form.locator('button[type="submit"]')).toHaveCount(1)
        for (const name of ['Continue with Google', 'Continue with Apple']) {
          const alternative = page.getByRole('button', { name })
          await expect(alternative).toHaveAttribute('type', 'button')
          expect(
            await alternative.evaluate((button) =>
              button instanceof HTMLButtonElement ? !button.form : false,
            ),
          ).toBe(true)
        }
        await expect(page.locator('[role="dialog"]')).toHaveCount(1)
        await expect(
          page.locator('[role="dialog"]').getByRole('heading', {
            name: 'Log in or sign up',
          }),
        ).toBeVisible()

        const widget = page.locator('#nook-auth-widget')
        await expect(widget.getByText('Ready to sign in')).toBeVisible()
        await widget.getByRole('button', { name: 'Sign in' }).click()
        // The form records its submitted identity before navigating and unmounting.
        await expect(page).toHaveURL(new URL('/plain/success', airbnbUrl).href)
        await expect(page.getByTestId('mock-auth-success')).toHaveText(
          'Authentication complete',
          { timeout: 20_000 },
        )
        await expect
          .poll(() =>
            page.evaluate<
              SubmissionEvidencePollState,
              SubmissionEvidencePollRequest
            >(
              ({ key, absentKind, presentKind }) => {
                const value = sessionStorage.getItem(key)
                if (typeof value === 'string') {
                  return { kind: presentKind, value }
                }
                return { kind: absentKind }
              },
              {
                key: 'airbnb-submission-evidence',
                absentKind: SubmissionEvidencePollKind.Absent,
                presentKind: SubmissionEvidencePollKind.Present,
              },
            ),
          )
          .toEqual({
            kind: SubmissionEvidencePollKind.Present,
            value: JSON.stringify({
              submittedControl: AirbnbAuthControl.Continue,
              identityMatch: AirbnbAuthIdentityMatch.Matched,
              primaryActivation: AirbnbAuthInteractionState.Activated,
              alternativeActivationCount: 0,
            }),
          })
        expect(interceptedAirbnbRequestCount).toBeGreaterThan(1)
        expect(forbiddenAuthenticationRequests).toEqual([])
        await page.close()
      } finally {
        await paired.context.close()
        await mockAuth.close()
      }
    })
  }
}
