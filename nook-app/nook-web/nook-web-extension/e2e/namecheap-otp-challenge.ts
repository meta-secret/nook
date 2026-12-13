import {
  expect,
  type Locator,
  type Page,
  type Route,
  type TestInfo,
} from '@playwright/test'
import { Effect } from 'effect'
import {
  launchPairedPasskeyExtension,
  saveVaultAuthenticator,
  unlockExtensionPopupPasskey,
} from './helpers/paired-passkey-extension'
import { NamecheapSidePanelFill } from './namecheap-side-panel-fill'
import { RealSidePanel } from './helpers/real-side-panel'

type NamecheapOtpEnvironment = Awaited<
  ReturnType<typeof launchPairedPasskeyExtension>
>
type NamecheapOtpScenarioContext = { readonly self: NamecheapOtpScenario }
type NamecheapOtpDocumentResponse = Parameters<Route['fulfill']>[0]
type NamecheapOtpButtonOptions = Parameters<Locator['getByRole']>[1]

/** Synthetic page using the observed field attributes and local card structure. */
export class NamecheapOtpScenario {
  private readonly generatorContext: NamecheapOtpScenarioContext = {
    self: this,
  }
  private submissions = 0
  private navigationRequests = 0

  constructor(private readonly testInfo: TestInfo) {}

  run(): Promise<void> {
    return Effect.runPromise(
      Effect.acquireUseRelease(
        Effect.tryPromise(() => launchPairedPasskeyExtension(this.testInfo)),
        this.exercise.bind(this),
        (paired) =>
          Effect.tryPromise(paired.context.close.bind(paired.context)),
      ),
    )
  }

  runSidePanelFill(): Promise<void> {
    return Effect.runPromise(
      Effect.acquireUseRelease(
        Effect.tryPromise(() => launchPairedPasskeyExtension(this.testInfo)),
        this.exerciseSidePanel.bind(this),
        (paired) =>
          Effect.tryPromise(paired.context.close.bind(paired.context)),
      ),
    )
  }

  private exerciseSidePanel = Effect.fn(
    this.generatorContext,
    function* (paired: NamecheapOtpEnvironment) {
      yield* this.saveSidePanelAuthenticator(paired.vaultPage)
      yield* Effect.tryPromise(() =>
        unlockExtensionPopupPasskey(paired.context, paired.extensionId),
      )
      const [worker] = paired.context.serviceWorkers()
      switch (true) {
        case !!worker:
          break
        case true:
        default:
          throw new Error('Expected the paired extension worker')
      }
      const manualFill = new NamecheapSidePanelFill(worker)
      const page = yield* Effect.tryPromise(() => paired.context.newPage())
      yield* Effect.tryPromise(() =>
        page.route('https://namecheap.com/**', this.fulfill.bind(this)),
      )
      const challengeUrl = 'https://namecheap.com/twofa/totp/'
      yield* Effect.tryPromise(() => page.goto(challengeUrl))
      const input = page.locator('[data-ncid="verification-otp"]')
      yield* Effect.tryPromise(() => expect(input).toHaveValue(''))
      // Obtain only the legitimate synthetic selection's opaque account IDs
      // and session generation. No code or observation binding is retained.
      const selectedAccount = manualFill.observeSelectedAccount(
        'https://namecheap.com',
      )
      const fillButton: NamecheapOtpButtonOptions = { name: 'Fill 2FA code' }
      yield* Effect.tryPromise(() =>
        page
          .locator('#nook-auth-widget')
          .getByRole('button', fillButton)
          .click(),
      )
      // The click opens the real side panel, where the item is chosen.
      const sidePanel = yield* Effect.tryPromise(() =>
        RealSidePanel.attach(paired.userDataDir),
      )
      const picker = sidePanel.page.getByTestId('authenticator-picker')
      const accountButton: NamecheapOtpButtonOptions = { name: /Namecheap/ }
      yield* Effect.tryPromise(() =>
        picker.getByRole('button', accountButton).click(),
      )
      const account = yield* Effect.tryPromise(() => selectedAccount)
      yield* Effect.tryPromise(() => expect(input).toHaveValue(/^\d{6}$/))
      yield* Effect.tryPromise(() => sidePanel.detach())
      yield* Effect.tryPromise(() =>
        expect(page.locator('body')).toHaveAttribute('data-submissions', '0'),
      )
      // A new document removes all prior field observations and bindings.
      // The explicit receiver must discover and revalidate the original GET
      // form itself; picker authorization is not a substitute for discovery.
      yield* Effect.tryPromise(() => page.reload())
      yield* Effect.tryPromise(() => expect(input).toHaveValue(''))
      // The reloaded page offers its code fill once it has found the field.
      yield* Effect.tryPromise(() =>
        expect(
          page.locator('#nook-auth-widget').getByRole('button', fillButton),
        ).toBeVisible(),
      )
      const request: Parameters<NamecheapSidePanelFill['fill']>[0] = {
        account,
        url: challengeUrl,
      }
      yield* Effect.tryPromise(() => manualFill.fill(request))
      yield* Effect.tryPromise(() => expect(input).toHaveValue(/^\d{6}$/))
      yield* Effect.tryPromise(() =>
        expect(page.locator('body')).toHaveAttribute('data-submissions', '0'),
      )
      yield* Effect.tryPromise(() => expect(page).toHaveURL(challengeUrl))
      expect(this.submissions).toBe(0)
      expect(this.navigationRequests).toBe(2)
    },
  )

  private saveSidePanelAuthenticator = Effect.fn(function* (vaultPage: Page) {
    yield* Effect.tryPromise(() =>
      vaultPage.getByTestId('add-secret-btn').click(),
    )
    yield* Effect.tryPromise(() =>
      vaultPage.getByTestId('item-type-authenticator').click(),
    )
    yield* Effect.tryPromise(() =>
      vaultPage.getByTestId('authenticator-issuer').fill('Namecheap'),
    )
    yield* Effect.tryPromise(() =>
      vaultPage
        .getByTestId('authenticator-account')
        .fill('manual-fill@nook.test'),
    )
    yield* Effect.tryPromise(() =>
      vaultPage
        .getByTestId('authenticator-website')
        .fill('https://namecheap.com'),
    )
    yield* Effect.tryPromise(() =>
      vaultPage.getByTestId('authenticator-secret').fill('JBSWY3DPEHPK3PXP'),
    )
    yield* Effect.tryPromise(() =>
      vaultPage.getByTestId('save-secret-btn').click(),
    )
    yield* Effect.tryPromise(() =>
      expect(
        vaultPage
          .getByTestId('vault-group-authenticator')
          .getByTestId('secret-row'),
      ).toBeVisible(),
    )
  })

  private fulfill(route: Route): Promise<void> {
    switch (route.request().isNavigationRequest()) {
      case true:
        this.navigationRequests += 1
        break
      case false:
        break
    }
    switch (route.request().method()) {
      case 'POST':
        this.submissions += 1
        break
    }
    const response: NamecheapOtpDocumentResponse = {
      contentType: 'text/html',
      body: `<!doctype html><html><body data-submissions="0">
        <!-- The site header carries a closed Sign in dropdown with its own
             username and password: hidden, it lends nothing to the OTP form. -->
        <header><div class="gb-dropdown__holder" style="display:none">
          <form class="gb-login-form" method="post" action="/myaccount/login/">
            <input type="text" name="LoginUserName" autocomplete="off" placeholder="Username">
            <input type="password" name="LoginPassword" autocomplete="off" placeholder="Password">
            <button type="submit">Sign In</button>
          </form>
        </div></header>
        <fragment><fragment-app-test><div><form class="gb-totp-form">
          <div><div style="display:flex"><div class="gb-scope twofa"><div class="gb-panel">
            <header class="gb-panel__header"><h1>Enter OTP Code</h1></header>
            <div class="gb-panel__body">
              <label class="gb-d-block gb-mb-1">Open the two-factor authentication app on your device to view your authentication code.</label>
              <input type="tel" class="gb-form-control gb-mb-small " autocomplete="off" placeholder="Enter OTP Code" data-ncid="verification-otp">
              <p class="gb-text-base gb-my-2"><a href="/twofa/backup/">Want to use a Backup Code?</a></p>
              <div><button type="button">Cancel</button><button type="submit">Submit</button></div>
            </div>
          </div></div></div></div>
        </form></div></fragment-app-test></fragment>
        <script>
          document.querySelector('form.gb-totp-form').addEventListener('submit', () => {
            document.body.dataset.submissions = String(Number(document.body.dataset.submissions) + 1)
          })
          document.querySelector('[data-ncid="verification-otp"]').focus()
        </script>
      </body></html>`,
    }
    return route.fulfill(response)
  }

  private removeAuthenticationSemantics(page: Page): Promise<void> {
    return page.locator('form.gb-totp-form').evaluate((form) => {
      form.querySelector('input')?.setAttribute('placeholder', 'Coupon code')
      form.querySelector('input')?.setAttribute('name', 'coupon')
      form.querySelector('input')?.removeAttribute('inputmode')
      form.querySelector('input')?.removeAttribute('maxlength')
      form.querySelector('a')?.remove()
      form.querySelector('button[type="submit"]')?.replaceChildren('Apply')
      document.querySelector('h1')?.replaceChildren('Apply discount')
      document.querySelector('p')?.replaceChildren('Enter your coupon code.')
    })
  }

  private exercise = Effect.fn(
    this.generatorContext,
    function* (paired: NamecheapOtpEnvironment) {
      yield* Effect.tryPromise(() =>
        saveVaultAuthenticator(
          paired.vaultPage,
          'Unrelated issuer',
          'chosen-authenticator@nook.test',
          'JBSWY3DPEHPK3PXP',
        ),
      )
      const page = yield* Effect.tryPromise(() => paired.context.newPage())
      yield* Effect.tryPromise(() =>
        page.route('https://namecheap.com/**', this.fulfill.bind(this)),
      )
      const challengeUrl =
        'https://namecheap.com/twofa/totp/?ReturnUrl=%2Fmyaccount%2F'
      yield* Effect.tryPromise(() => page.goto(challengeUrl))
      const input = page.locator('[data-ncid="verification-otp"]')
      yield* Effect.tryPromise(() => expect(input).toBeFocused())
      const widget = page.locator('#nook-auth-widget')
      yield* Effect.tryPromise(() =>
        expect(widget.getByText('Fill your 2FA code')).toBeVisible(),
      )
      yield* Effect.tryPromise(() => expect(input).toHaveValue(''))
      expect(this.submissions).toBe(0)
      expect(this.navigationRequests).toBe(1)
      // Keep the initial-load placeholder regression above, then model a
      // client-rendered challenge whose numeric hint arrives after its field.
      yield* Effect.tryPromise(() =>
        input.evaluate((field) => {
          field.removeAttribute('placeholder')
          field.setAttribute('type', 'text')
          field.setAttribute('maxlength', '6')
        }),
      )
      yield* Effect.tryPromise(() => expect(widget).toHaveCount(0))
      yield* Effect.tryPromise(() =>
        input.evaluate((field) => field.setAttribute('inputmode', 'numeric')),
      )
      yield* Effect.tryPromise(() =>
        expect(widget.getByText('Fill your 2FA code')).toBeVisible(),
      )
      yield* Effect.tryPromise(() => expect(input).toHaveValue(''))
      const fillButton: NamecheapOtpButtonOptions = { name: 'Fill 2FA code' }
      yield* Effect.tryPromise(() =>
        widget.getByRole('button', fillButton).click(),
      )
      // The click opens the real side panel, where the item is chosen.
      const sidePanel = yield* Effect.tryPromise(() =>
        RealSidePanel.attach(paired.userDataDir),
      )
      const picker = sidePanel.page.getByTestId('authenticator-picker')
      yield* Effect.tryPromise(() => expect(input).toHaveValue(''))
      yield* Effect.tryPromise(() =>
        expect(picker.getByText('Unrelated issuer')).toBeVisible(),
      )
      yield* Effect.tryPromise(() =>
        expect(page.locator('body')).not.toContainText(
          'chosen-authenticator@nook.test',
        ),
      )
      yield* Effect.tryPromise(() =>
        expect(page.locator('body')).not.toContainText('Unrelated issuer'),
      )
      const authenticatorButton: NamecheapOtpButtonOptions = {
        name: /Unrelated issuer/,
      }
      yield* Effect.tryPromise(() =>
        picker.getByRole('button', authenticatorButton).click(),
      )
      yield* Effect.tryPromise(() => expect(input).toHaveValue(/^\d{6}$/))
      yield* Effect.tryPromise(() => expect(picker).toHaveCount(0))
      yield* Effect.tryPromise(() => sidePanel.detach())
      yield* Effect.tryPromise(() => expect(page).toHaveURL(challengeUrl))
      expect(this.submissions).toBe(0)
      expect(this.navigationRequests).toBe(1)

      // Retain the mounted widget while the field becomes a non-auth code;
      // its removal proves the existing classifier processed the mutation.
      yield* Effect.tryPromise(() => this.removeAuthenticationSemantics(page))
      yield* Effect.tryPromise(() => expect(widget).toHaveCount(0))
      yield* Effect.tryPromise(() => input.clear())
      yield* Effect.tryPromise(() => input.focus())
      yield* Effect.tryPromise(() => expect(input).toHaveValue(''))
      yield* Effect.tryPromise(() => expect(widget).toHaveCount(0))
      expect(this.submissions).toBe(0)
    },
  )
}
