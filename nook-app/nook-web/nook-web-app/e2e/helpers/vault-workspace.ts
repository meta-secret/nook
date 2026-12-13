interface WorkspaceSelectors {
  readonly firstRun: string
  readonly row: string
  readonly header: string
  readonly hub: string
  readonly page: string
  readonly back: string
}

/** The archived Simple bundle has a fixed UI contract. Select the release
 * before navigation so a missing control always fails on its own page. */
export class VaultWorkspace {
  static readonly current = new VaultWorkspace({
    firstRun: '[data-testid="first-run-create-keyring-btn"]',
    row: '[data-testid="keyring-vault-row"]',
    header: '[data-testid="header-keyrings-btn"]',
    hub: '[data-testid="keyrings-hub"]',
    page: '[data-testid="keyring-page"]',
    back: '[data-testid="keyring-page-back"]',
  })

  static readonly simpleV301 = new VaultWorkspace({
    firstRun: '[data-testid="first-run-create-identity-btn"]',
    row: '[data-testid="identity-vault-row"]',
    header: '[data-testid="header-identities-btn"]',
    hub: '[data-testid="identities-hub"]',
    page: '[data-testid="identity-page"]',
    back: '[data-testid="identity-page-back"]',
  })

  private constructor(readonly selectors: WorkspaceSelectors) {}

  get openRow() {
    return `${this.selectors.row}[data-state="open"]`
  }

  get availableRow() {
    return `${this.selectors.row}[data-state="available"]`
  }
}
