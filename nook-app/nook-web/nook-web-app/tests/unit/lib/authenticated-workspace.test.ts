import { afterEach, describe, expect, test } from 'vitest'
import {
  AuthenticatedWorkspaceObservation,
  AuthenticatedWorkspaceState,
  type AuthenticatedWorkspaceVisibility,
} from '../../../e2e/helpers/authenticated-workspace'
import { VaultWorkspace } from '../../../e2e/helpers/vault-workspace'

afterEach(() => {
  document.body.replaceChildren()
})

test('the archived Simple workspace targets only v3.0.1 controls', () => {
  document.body.innerHTML = `
    <button data-testid="first-run-create-identity-btn">Create</button>
    <button data-testid="identity-vault-row" data-state="open">Open</button>
    <button data-testid="identity-vault-row" data-state="available">Unlock</button>
  `
  const archived = VaultWorkspace.simpleV301
  expect(document.querySelector(archived.selectors.firstRun)?.textContent).toBe(
    'Create',
  )
  expect(document.querySelector(archived.openRow)?.textContent).toBe('Open')
  expect(document.querySelector(archived.availableRow)?.textContent).toBe(
    'Unlock',
  )
  const current = VaultWorkspace.current
  expect(document.querySelector(current.selectors.firstRun)).toBeFalsy()
  expect(document.querySelector(current.openRow)).toBeFalsy()
  expect(document.querySelector(current.availableRow)).toBeFalsy()
})

describe('authenticated workspace observation', () => {
  test('admits the canonical shell when a stale route panel is hidden', () => {
    document.body.innerHTML = `
      <main data-testid="authenticated-shell"></main>
      <section data-testid="login-gate" hidden>
        <div data-testid="devices-access-dashboard"></div>
      </section>
    `
    const shell = document.querySelector<HTMLElement>(
      '[data-testid="authenticated-shell"]',
    )
    const loginGate = document.querySelector<HTMLElement>(
      '[data-testid="login-gate"]',
    )
    if (!shell || !loginGate) throw new Error('expected workspace fixture')

    const visibility: AuthenticatedWorkspaceVisibility = {
      authenticatedShellVisible: !shell.hidden,
      loginGateVisible: !loginGate.hidden,
    }
    const observation = new AuthenticatedWorkspaceObservation(visibility)

    expect(observation.state()).toBe(AuthenticatedWorkspaceState.Unlocked)
  })

  test('rejects a shell while the authentication gate is visible', () => {
    const visibility: AuthenticatedWorkspaceVisibility = {
      authenticatedShellVisible: true,
      loginGateVisible: true,
    }
    const observation = new AuthenticatedWorkspaceObservation(visibility)

    expect(observation.state()).toBe(AuthenticatedWorkspaceState.Locked)
  })
})
