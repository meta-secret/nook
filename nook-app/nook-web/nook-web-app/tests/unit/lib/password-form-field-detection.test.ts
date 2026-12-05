import { afterEach, describe, expect, test, vi } from 'vitest'
import {
  AuthenticationWorkflowScopeDiagnosticDisposition,
  AuthenticationWorkflowScopeDiagnosticBuilder,
  DisabledAuthenticationWorkflowScopeDiagnosticSink,
  type AuthenticationWorkflowScopeDiagnostic,
} from '../../../../nook-web-shared/src/extension/password-form-scope-diagnostics'
import {
  AuthenticationFieldCandidateDisposition,
  AuthenticationFieldCandidateKind,
  AuthenticationFieldCandidateSelectorMatch,
  AuthenticationFieldCandidateTypeCategory,
  AuthenticationFieldCandidateAutocompleteCategory,
  AuthenticationFieldCandidateDiagnosticBuilder,
  DisabledAuthenticationFieldCandidateDiagnosticSink,
  type AuthenticationFieldCandidateDiagnostic,
} from '../../../../nook-web-shared/src/extension/password-form-field-candidate-diagnostics'
import {
  AuthenticationSelectorEntryDiagnosticBuilder,
  DisabledAuthenticationSelectorEntryDiagnosticSink,
  type AuthenticationSelectorEntryDiagnostic,
  type AuthenticationSelectorEntryDiagnosticSink,
} from '../../../../nook-web-shared/src/extension/password-form-selector-entry-diagnostics'
import {
  PasswordFormQueryKind,
  PasswordFormScopeKind,
  type PasswordFormObservation,
  passwordFormInteraction,
  passwordFieldDiscovery,
} from '../../../../nook-web-shared/src/extension/password-forms'

const wholeDocumentOneTimeCodeFieldQuery: Parameters<
  typeof passwordFieldDiscovery.findOneTimeCodeFields
>[0] = {}

class PasswordFieldTestFixture {
  static input(selector: string): HTMLInputElement {
    const input = document.querySelector(selector)
    if (!(input instanceof HTMLInputElement))
      throw new Error(`expected input fixture ${selector}`)
    return input
  }
}

function observedAuthenticationWorkflow(): PasswordFormObservation {
  const observation =
    passwordFormInteraction.summarizeAuthenticationWorkflowForms()[0]
  if (!observation) throw new Error('expected an authentication workflow')
  return observation
}

afterEach(() => {
  vi.restoreAllMocks()
  document.body.replaceChildren()
  passwordFieldDiscovery.setWorkflowScopeDiagnosticSink(
    new DisabledAuthenticationWorkflowScopeDiagnosticSink(),
  )
  passwordFieldDiscovery.setFieldCandidateDiagnosticSink(
    new DisabledAuthenticationFieldCandidateDiagnosticSink(),
  )
  passwordFieldDiscovery.setSelectorEntryDiagnosticSink(
    new DisabledAuthenticationSelectorEntryDiagnosticSink(),
  )
})

describe('authentication field detection', () => {
  test('production discovery skips diagnostic projections and their extra document queries', () => {
    const candidates = vi.spyOn(
      AuthenticationFieldCandidateDiagnosticBuilder.prototype,
      'build',
    )
    const entries = vi.spyOn(
      AuthenticationSelectorEntryDiagnosticBuilder.prototype,
      'build',
    )
    const scopes = vi.spyOn(
      AuthenticationWorkflowScopeDiagnosticBuilder.prototype,
      'build',
    )
    document.body.innerHTML =
      '<form><input autocomplete="username" name="username"><input type="password" autocomplete="current-password"></form>'
    const query = vi.spyOn(document, 'querySelector')
    const queryAll = vi.spyOn(document, 'querySelectorAll')
    const request: Parameters<
      typeof passwordFieldDiscovery.findUsernameFields
    >[0] = {}
    expect(passwordFieldDiscovery.findUsernameFields(request)).toEqual([
      PasswordFieldTestFixture.input('[name=username]'),
    ])
    expect(query).not.toHaveBeenCalledWith('#identifierId')
    expect(queryAll).not.toHaveBeenCalledWith('input')
    document.body.innerHTML =
      '<section><input id="identifierId" name="identifier" type="text" autocomplete="username webauthn"><button type="button">Review profile</button></section>'
    expect(
      passwordFormInteraction.summarizeAuthenticationWorkflowForms(),
    ).toEqual([])
    expect(candidates).not.toHaveBeenCalled()
    expect(entries).not.toHaveBeenCalled()
    expect(scopes).not.toHaveBeenCalled()
  })

  test('records selector-entry facts before filtering Google identifier fields', () => {
    const diagnostics: AuthenticationSelectorEntryDiagnostic[] = []
    const selectorEntryDiagnosticSink: AuthenticationSelectorEntryDiagnosticSink =
      {
        recordSelectorEntryDiagnostic: (diagnostic) =>
          diagnostics.push(diagnostic),
      }
    passwordFieldDiscovery.setSelectorEntryDiagnosticSink(
      selectorEntryDiagnosticSink,
    )
    window.history.replaceState(
      {},
      '',
      '/v3/signin/identifier?flowName=GlifWebSignIn',
    )
    document.body.innerHTML = `
      <main id="signin-view" class="shell user@example.test">
        <section id="identifier-shell" class="identifier-shell">
          <input id="identifierId" name="identifier" type="text" autocomplete="username webauthn" aria-label="Email or phone" />
        </section>
      </main>
    `

    expect(passwordFieldDiscovery.findUsernameFields({})).toEqual([])
    expect(diagnostics).toHaveLength(1)
    expect(diagnostics[0]).toMatchObject({
      origin: window.location.origin,
      inputCount: 1,
      identifierIdPresent: true,
      rootKind: 'document',
      frameKind: 'top-frame',
      usernameFieldCount: 0,
    })
    expect(JSON.stringify(diagnostics[0])).not.toContain('/v3/signin')
    expect(JSON.stringify(diagnostics[0])).not.toContain('flowName')
    expect(JSON.stringify(diagnostics[0])).not.toContain('user@example.test')
    expect(JSON.stringify(diagnostics[0])).not.toContain('Email or phone')
  })

  test('records sanitized selector and eligibility details before workflow scope construction', () => {
    const diagnostics: AuthenticationFieldCandidateDiagnostic[] = []
    passwordFieldDiscovery.setFieldCandidateDiagnosticSink({
      recordFieldCandidateDiagnostic: (diagnostic) =>
        diagnostics.push(diagnostic),
    })
    window.history.replaceState({}, '', '/v3/signin/identifier')
    document.body.innerHTML = `
      <main id="signin-view" class="shell user@example.test">
        <section id="identifier-shell" class="identifier-shell">
          <input id="identifierId" name="identifier" type="text" autocomplete="username webauthn" aria-label="Email or phone" />
        </section>
      </main>
    `

    expect(
      passwordFormInteraction.summarizeAuthenticationWorkflowForms(),
    ).toEqual([])
    const rejected = diagnostics.find(
      (diagnostic) =>
        diagnostic.candidateKind ===
          AuthenticationFieldCandidateKind.Username &&
        diagnostic.selectorMatch ===
          AuthenticationFieldCandidateSelectorMatch.UsernameSemantic &&
        diagnostic.disposition ===
          AuthenticationFieldCandidateDisposition.Rejected,
    )
    if (!rejected)
      throw new Error('expected rejected Google identifier candidate')
    expect(rejected).toMatchObject({
      typeCategory: AuthenticationFieldCandidateTypeCategory.Text,
      autocompleteCategories: [
        AuthenticationFieldCandidateAutocompleteCategory.Username,
        AuthenticationFieldCandidateAutocompleteCategory.WebAuthn,
      ],
      disabled: false,
      readOnly: false,
      renderability: 'rendered',
      rootKind: 'document',
      frameKind: 'top-frame',
    })
    expect(rejected.ancestors).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          tag: 'section',
          idTokens: ['identifier-shell'],
          classTokens: ['identifier-shell'],
        }),
      ]),
    )
    expect(JSON.stringify(rejected)).not.toContain('user@example.test')
    expect(JSON.stringify(rejected)).not.toContain('Email or phone')
  })

  test('records sanitized scope gates for a rejected form-less candidate', () => {
    const diagnostics: AuthenticationWorkflowScopeDiagnostic[] = []
    passwordFieldDiscovery.setWorkflowScopeDiagnosticSink({
      recordWorkflowScopeDiagnostic: (diagnostic) =>
        diagnostics.push(diagnostic),
    })
    window.history.replaceState({}, '', '/home')
    document.body.innerHTML = `
      <main id="signin-view" class="shell user@example.test">
        <section class="identifier-shell">
          <input id="identifierId" name="identifier" type="text" autocomplete="username webauthn" aria-label="Email or phone" />
        </section>
        <section class="identifier-actions">
          <button type="button">Review profile</button>
        </section>
      </main>
    `

    expect(
      passwordFormInteraction.summarizeAuthenticationWorkflowForms(),
    ).toEqual([])
    expect(diagnostics.length).toBeGreaterThan(0)
    const rejected = diagnostics.find(
      (diagnostic) =>
        diagnostic.disposition ===
        AuthenticationWorkflowScopeDiagnosticDisposition.Rejected,
    )
    if (!rejected) throw new Error('expected rejected scope diagnostics')
    expect(rejected.candidateCount).toBe(1)
    expect(rejected.ancestors[0]).toMatchObject({
      tag: 'section',
      classTokens: ['identifier-shell'],
    })
    expect(rejected.controls).toEqual([])
    expect(JSON.stringify(rejected.ancestors)).not.toContain(
      'user@example.test',
    )
    expect(rejected.gates).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ gate: 'semantic-submit-control' }),
        expect.objectContaining({ gate: 'unambiguous-login-activation' }),
        expect.objectContaining({ gate: 'foreign-scope-not-swallowed' }),
      ]),
    )
  })

  test('admits the nested Google identifier field beside its wrapper activation', () => {
    window.history.replaceState(
      {},
      '',
      '/v3/signin/identifier?flowName=GlifWebSignIn',
    )
    document.body.innerHTML = `
      <main class="Svhjgc">
        <section class="Em2Ord">
          <div class="AFTWye">
            <div class="rFrNMe">
              <div class="aCsJod">
                <div class="aXBtI">
                  <div class="Xb9hP">
                    <input id="identifierId" name="identifier" type="text" autocomplete="username webauthn" aria-label="Email or phone" />
                  </div>
                </div>
              </div>
            </div>
          </div>
          <div id="identifierNext"><div role="button"><span>Next</span></div></div>
          <button type="button">Create account</button>
        </section>
      </main>
    `

    const observations =
      passwordFormInteraction.summarizeAuthenticationWorkflowForms()
    expect(observations).toHaveLength(1)
    expect(observations[0]?.summary).toMatchObject({
      usernameFieldCount: 1,
      passwordFieldCount: 0,
    })
    expect(observations[0]?.root).toBe(document.querySelector('section'))
  })

  test('uses an authentication control after a generic help button', () => {
    document.body.innerHTML = `
      <form method="post" action="/next">
        <input type="email" name="primary" />
        <input type="password" autocomplete="current-password" />
        <button type="button">Help</button>
        <button type="submit">Sign in</button>
      </form>
    `
    expect(observedAuthenticationWorkflow().summary.usernameFieldCount).toBe(1)
  })

  test('uses an externally associated authentication control', () => {
    document.body.innerHTML = `
      <form id="login" method="post" action="/next">
        <input type="email" name="primary" />
        <input type="password" autocomplete="current-password" />
      </form>
      <button type="submit" form="login">Sign in</button>
    `
    expect(observedAuthenticationWorkflow().summary.usernameFieldCount).toBe(1)
  })

  test('preserves the conventional user id for Rust username classification', () => {
    document.body.innerHTML = `
      <form method="post" action="/auth/login">
        <input id="user" type="text" />
        <input type="password" autocomplete="current-password" />
        <button type="submit">Sign in</button>
      </form>
    `
    expect(observedAuthenticationWorkflow().summary.usernameFieldCount).toBe(1)
  })

  test('returns externally associated fields in document order', () => {
    document.body.innerHTML = `
      <input id="before-user" form="login" autocomplete="username" />
      <input id="before-password" form="login" type="password" />
      <input id="before-otp" form="login" autocomplete="one-time-code" />
      <form id="login" method="post" action="/auth/login">
        <input id="inside-user" autocomplete="username" />
        <input id="inside-password" type="password" />
        <input id="inside-otp" autocomplete="one-time-code" />
      </form>
      <input id="after-user" form="login" autocomplete="username" />
      <input id="after-password" form="login" type="password" />
      <input id="after-otp" form="login" autocomplete="one-time-code" />
    `
    const owner = document.querySelector<HTMLFormElement>('#login')
    if (!owner) throw new Error('expected the owned authentication form')
    const query: Parameters<
      typeof passwordFieldDiscovery.findUsernameFields
    >[0] = {
      root: document,
      formScope: { kind: PasswordFormScopeKind.Owned, owner },
    }
    expect(
      passwordFieldDiscovery.findUsernameFields(query).map((field) => field.id),
    ).toEqual(['before-user', 'inside-user', 'after-user'])
    expect(
      passwordFieldDiscovery.findPasswordFields(query).map((field) => field.id),
    ).toEqual(['before-password', 'inside-password', 'after-password'])
    expect(
      passwordFieldDiscovery
        .findOneTimeCodeFields(query)
        .map((field) => field.id),
    ).toEqual(['before-otp', 'inside-otp', 'after-otp'])
  })

  test('matches externally associated fields when the form id is not a CSS identifier', () => {
    const owner = document.createElement('form')
    owner.id = ['login"', ' input, form[data-owner="hostile'].join('')
    owner.method = 'post'
    owner.action = '/auth/login'
    const username = document.createElement('input')
    username.autocomplete = 'username'
    username.setAttribute('form', owner.id)
    const password = document.createElement('input')
    password.type = 'password'
    password.setAttribute('form', owner.id)
    document.body.append(username, owner, password)

    const query: Parameters<
      typeof passwordFieldDiscovery.findUsernameFields
    >[0] = {
      root: document,
      formScope: { kind: PasswordFormScopeKind.Owned, owner },
    }
    expect(passwordFieldDiscovery.findUsernameFields(query)).toEqual([username])
    expect(passwordFieldDiscovery.findPasswordFields(query)).toEqual([password])
  })

  test('keeps form-less fields together with a sibling Sign in button', () => {
    document.body.innerHTML = `
      <div class="panel">
        <div><input autocomplete="username" /></div>
        <div><input type="password" autocomplete="current-password" /></div>
        <button type="button">Sign in</button>
      </div>
    `
    const observation =
      passwordFormInteraction.summarizeAuthenticationWorkflowForms()[0]
    if (!observation) {
      throw new Error('expected a form-less login workflow')
    }
    expect(observation.summary.usernameFieldCount).toBe(1)
    expect(observation.summary.passwordFieldCount).toBe(1)
    const facts = passwordFormInteraction.authenticationPageObservationFacts({
      observation,
      authenticatorSetupHint: 'absent',
      backupCodesHint: false,
    })
    expect(facts.detailedAdvanceControl).toMatchObject({
      kind: 'observed',
    })
  })

  test('keeps a passkey-only form when the only password field is a hidden decoy', () => {
    document.body.innerHTML = `
      <form method="post" id="passkey-login" action="/login">
        <input type="password" hidden autocomplete="current-password" />
        <button type="button">Sign in with a passkey</button>
      </form>
    `

    expect(
      passwordFormInteraction
        .summarizeAuthenticationWorkflowForms()
        .some(
          (observation) =>
            observation.formScope.kind === PasswordFormScopeKind.Owned &&
            observation.formScope.owner.id === 'passkey-login',
        ),
    ).toBe(true)
  })

  test('does not count or fill credential fields inside an inert ancestor', () => {
    document.body.innerHTML = `
      <form method="post" aria-label="Login" action="/auth/login">
        <div inert>
          <input id="dormant-user" autocomplete="username" />
          <input id="dormant-pass" type="password" autocomplete="current-password" />
        </div>
        <button type="submit">Sign in</button>
      </form>
    `

    const observation =
      passwordFormInteraction.summarizeAuthenticationWorkflowForms()[0]
    if (observation) {
      const facts = passwordFormInteraction.authenticationPageObservationFacts({
        observation,
        authenticatorSetupHint: 'absent',
        backupCodesHint: false,
      })
      expect(facts.fields.usernameFieldCount).toBe(0)
      expect(facts.fields.currentPasswordFieldCount).toBe(0)
    }
    const fillArgs: Parameters<
      typeof passwordFormInteraction.fillLoginCredentials
    >[0] = {
      credentials: {
        username: 'vault-user',
        password: 'vault-pass',
      },
      kind: PasswordFormQueryKind.Root,
      root: document,
    }
    expect(passwordFormInteraction.fillLoginCredentials(fillArgs)).toBe(false)
    expect(PasswordFieldTestFixture.input('#dormant-user').value).toBe('')
    expect(PasswordFieldTestFixture.input('#dormant-pass').value).toBe('')
  })

  test('fills live credentials and leaves inert sibling fields untouched', () => {
    document.body.innerHTML = `
      <form method="post" aria-label="Login" action="/auth/login">
        <div inert>
          <input id="dormant-user" autocomplete="username" />
          <input id="dormant-pass" type="password" autocomplete="current-password" />
        </div>
        <input id="live-user" autocomplete="username" />
        <input id="live-pass" type="password" autocomplete="current-password" />
        <button type="submit">Sign in</button>
      </form>
    `

    const fillArgs: Parameters<
      typeof passwordFormInteraction.fillLoginCredentials
    >[0] = {
      credentials: {
        username: 'vault-user',
        password: 'vault-pass',
      },
      kind: PasswordFormQueryKind.Root,
      root: document,
    }
    expect(passwordFormInteraction.fillLoginCredentials(fillArgs)).toBe(true)
    expect(PasswordFieldTestFixture.input('#live-user').value).toBe(
      'vault-user',
    )
    expect(PasswordFieldTestFixture.input('#live-pass').value).toBe(
      'vault-pass',
    )
    expect(PasswordFieldTestFixture.input('#dormant-user').value).toBe('')
    expect(PasswordFieldTestFixture.input('#dormant-pass').value).toBe('')
  })

  test.each([
    ['input', 'reassign'],
    ['change', 'disassociate'],
    ['input', 'retag'],
  ] as const)(
    'does not disclose a password after username %s handlers %s its field',
    (eventName, mutation) => {
      document.body.innerHTML = `
        <form method="post" id="approved"><button type="submit">Sign in</button></form>
        <form method="post" id="other"></form>
        <input id="username" autocomplete="username" form="approved" />
        <input id="password" type="password" autocomplete="current-password" form="approved" />
      `
      const username = PasswordFieldTestFixture.input('#username')
      const password = PasswordFieldTestFixture.input('#password')
      username.addEventListener(eventName, () => {
        if (mutation === 'reassign') password.setAttribute('form', 'other')
        if (mutation === 'disassociate') password.removeAttribute('form')
        if (mutation === 'retag') password.type = 'text'
      })
      const fillArgs: Parameters<
        typeof passwordFormInteraction.fillLoginCredentials
      >[0] = {
        credentials: { username: 'vault-user', password: 'vault-pass' },
        kind: PasswordFormQueryKind.Root,
        root: document,
      }
      expect(passwordFormInteraction.fillLoginCredentials(fillArgs)).toBe(false)
      expect(password.value).toBe('')
    },
  )

  test('transports an external form-associated passkey control with owned-form scope', () => {
    document.body.innerHTML = `
      <form method="post" id="login" action="/login">
        <input autocomplete="username" />
      </form>
      <button type="button" form="login">Sign in with a passkey</button>
    `

    const facts = passwordFormInteraction.authenticationPageObservationFacts({
      observation: observedAuthenticationWorkflow(),
      authenticatorSetupHint: 'absent',
      backupCodesHint: false,
    })
    expect(facts.authenticator.detailedPasskeyControl).toMatchObject({
      kind: 'candidates',
      observation: [
        {
          kind: 'labeled',
          observation: {
            label: 'Sign in with a passkey',
            ownership: 'owned-form',
          },
        },
      ],
    })
  })

  test('transports every passkey candidate for Rust selection', () => {
    document.body.innerHTML = `
      <button type="button" disabled>Use passkey</button>
      <button type="button">Sign in with a passkey</button>
    `

    const facts = passwordFormInteraction.authenticationPageObservationFacts({
      observation: observedAuthenticationWorkflow(),
      authenticatorSetupHint: 'absent',
      backupCodesHint: false,
    })
    expect(facts.authenticator.detailedPasskeyControl).toMatchObject({
      kind: 'candidates',
      observation: [
        { observation: { actionability: 'actionable' } },
        { observation: { actionability: 'inert' } },
      ],
    })
  })

  test('detects standard and common OTP fields without treating card security codes as 2FA', () => {
    document.body.innerHTML = `
      <form method="post">
        <input autocomplete="one-time-code" inputmode="numeric" />
        <input name="totp-token" type="tel" />
        <input name="otp-backup" style="display: none" />
        <div hidden><input id="mfa-preloaded" /></div>
        <input name="card-security-code" />
      </form>
    `

    expect(
      passwordFieldDiscovery.findOneTimeCodeFields(
        wholeDocumentOneTimeCodeFieldQuery,
      ),
    ).toHaveLength(2)
    expect(passwordFormInteraction.summarizePasswordForms()).toMatchObject({
      passwordFieldCount: 0,
      oneTimeCodeFieldCount: 2,
      formCount: 1,
    })
  })

  test('detects Namecheap-like OTP fields from placeholder and camelCase attributes', () => {
    document.body.innerHTML = `
      <div role="dialog">
        <h1>Enter OTP Code</h1>
        <p>Open the two-factor authentication app on your device.</p>
        <input
          id="Code"
          name="Code"
          type="text"
          placeholder="Enter OTP Code"
        />
        <button type="submit">Submit</button>
      </div>
      <form method="post">
        <label for="verify">Verification code</label>
        <input id="verify" name="VerificationCode" type="tel" />
      </form>
      <input name="hotpot-special" type="text" placeholder="Favorite dish" />
    `

    const fields = passwordFieldDiscovery.findOneTimeCodeFields(
      wholeDocumentOneTimeCodeFieldQuery,
    )
    expect(fields.map((field) => field.name)).toEqual([
      'Code',
      'VerificationCode',
    ])
    expect(
      passwordFormInteraction.summarizeAuthenticationWorkflowForms()[0]
        ?.summary,
    ).toMatchObject({
      oneTimeCodeFieldCount: 1,
    })
  })

  test('scopes form-less credentials with a sibling type-button advance control', () => {
    document.body.innerHTML = `
      <section>
        <div><input autocomplete="username" /></div>
        <div><input type="password" autocomplete="current-password" /></div>
        <button type="button">Sign in</button>
      </section>
    `
    const observation = observedAuthenticationWorkflow()
    expect(observation.summary.usernameFieldCount).toBe(1)
    expect(observation.summary.passwordFieldCount).toBe(1)
    const facts = passwordFormInteraction.authenticationPageObservationFacts({
      observation,
      authenticatorSetupHint: 'absent',
      backupCodesHint: false,
    })
    const detailed = facts.detailedAdvanceControl
    expect(detailed ? detailed.kind : 'absent').toBe('observed')
  })

  test('scopes form-less credentials with a sibling input type-button value', () => {
    document.body.innerHTML = `
      <section>
        <div><input autocomplete="username" /></div>
        <div><input type="password" autocomplete="current-password" /></div>
        <input type="button" value="Sign in" />
      </section>
    `
    const observation = observedAuthenticationWorkflow()
    expect(observation.summary.usernameFieldCount).toBe(1)
    expect(observation.summary.passwordFieldCount).toBe(1)
    const facts = passwordFormInteraction.authenticationPageObservationFacts({
      observation,
      authenticatorSetupHint: 'absent',
      backupCodesHint: false,
    })
    const detailed = facts.detailedAdvanceControl
    expect(detailed ? detailed.kind : 'absent').toBe('observed')
  })

  test('does not swallow an unrelated sibling password into a username Sign in scope', () => {
    document.body.innerHTML = `
      <section>
        <div>
          <input autocomplete="username" />
          <button type="button">Sign in</button>
        </div>
        <input id="unrelated-pass" type="password" autocomplete="current-password" />
      </section>
    `
    const observations =
      passwordFormInteraction.summarizeAuthenticationWorkflowForms()
    expect(
      observations.some(
        (observation) =>
          observation.summary.usernameFieldCount === 1 &&
          observation.summary.passwordFieldCount === 0,
      ),
    ).toBe(true)
    expect(
      observations.some(
        (observation) => observation.summary.passwordFieldCount > 0,
      ),
    ).toBe(false)
    const usernameOnly = observations.find(
      (observation) =>
        observation.summary.usernameFieldCount === 1 &&
        observation.summary.passwordFieldCount === 0,
    )
    if (!usernameOnly) {
      throw new Error('expected a username-only Sign in scope')
    }
    const fillArgs: Parameters<
      typeof passwordFormInteraction.fillLoginCredentials
    >[0] = {
      credentials: { username: 'vault-user', password: 'vault-pass' },
      kind: PasswordFormQueryKind.Scoped,
      root: usernameOnly.root,
      formScope: usernameOnly.formScope,
    }
    expect(passwordFormInteraction.fillLoginCredentials(fillArgs)).toBe(true)
    expect(PasswordFieldTestFixture.input('#unrelated-pass').value).toBe('')
  })

  test('does not treat a generic type-button as a form-less auth container', () => {
    document.body.innerHTML = `
      <section>
        <div><input autocomplete="username" /></div>
        <div><input type="password" autocomplete="current-password" /></div>
        <button type="button">Close</button>
      </section>
    `
    expect(
      passwordFormInteraction
        .summarizeAuthenticationWorkflowForms()
        .some(
          (observation) =>
            observation.summary.usernameFieldCount === 1 &&
            observation.summary.passwordFieldCount === 1,
        ),
    ).toBe(false)
  })

  test('rescans a closed dialog after it opens', () => {
    document.body.innerHTML = `
      <dialog>
        <section>
          <div><input autocomplete="username" /></div>
          <div><input type="password" autocomplete="current-password" /></div>
          <button type="button">Sign in</button>
        </section>
      </dialog>
    `
    expect(
      passwordFormInteraction.summarizeAuthenticationWorkflowForms(),
    ).toEqual([])
    document.querySelector('dialog')?.setAttribute('open', '')
    const observation = observedAuthenticationWorkflow()
    expect(observation.summary.usernameFieldCount).toBe(1)
    expect(observation.summary.passwordFieldCount).toBe(1)
  })
})
