/*
 * The website passkey consent card. It docks in the Pilot's top-right corner
 * in the companion's workspace style, leaves the page usable, and stays through the
 * ceremony: choose, then Saving…, then Saved or a visible failure. A page can
 * imitate any in-page UI, so the card never asks for a secret.
 */
import {
  BROWSER_MESSAGE_KEYS,
  type BrowserMessageKey,
} from '../lib/browser-message-keys'
import { WebsitePasskeyCeremony } from '../lib/webauthn-message-types'
import { IN_PAGE_SURFACE_THEME, WIDGET_HOST_ID } from './in-page-surface'
import { WebsitePasskeyUnavailableReason } from './webauthn-options-response'

export type PasskeyOption = {
  vaultStoreId: string
  vaultName: string
  account?: {
    credentialId: string
    userName: string
    userDisplayName: string
  }
}

export enum PasskeyPromptChoiceKind {
  Selected = 'selected',
  BrowserFallback = 'browser-fallback',
  Dismissed = 'dismissed',
}

export type PasskeyPromptChoice =
  | { kind: PasskeyPromptChoiceKind.Selected; option: PasskeyOption }
  | { kind: PasskeyPromptChoiceKind.BrowserFallback }
  | { kind: PasskeyPromptChoiceKind.Dismissed }

/** What Nook can offer for a request. */
export type PasskeyOffer = {
  options: PasskeyOption[]
  /** Set when Nook has nothing to offer: the card says why. */
  unavailable?: WebsitePasskeyUnavailableReason
}

export type PasskeyPromptRequest = PasskeyOffer & {
  ceremony: WebsitePasskeyCeremony
  /** The domain the passkey belongs to. */
  site: string
  /** What the site calls itself, or its domain. */
  siteName: string
  /** The account the site is registering, as the site names it. */
  userName?: string
}

export enum PasskeyLookupKind {
  Offer = 'offer',
  /** The request is one Nook declines; the site gets `NotAllowedError`. */
  Declined = 'declined',
}

/** Nook's answer when the card asks what it can offer. */
export type PasskeyLookup =
  | { kind: PasskeyLookupKind.Offer; offer: PasskeyOffer }
  | { kind: PasskeyLookupKind.Declined }

/** How a locked card gets Nook unlocked and asks again. */
export type PasskeyPromptUnlock = {
  /** Opens Nook where the person unlocks it; rejects when it cannot. */
  open: () => Promise<void>
  /** Asks Nook again once the person is back on the page. */
  lookup: () => Promise<PasskeyLookup>
}

enum PasskeyPromptState {
  Choosing = 'choosing',
  /** Nook is open elsewhere for the person to unlock it. */
  Unlocking = 'unlocking',
  /** Asking Nook again after the unlock. */
  Checking = 'checking',
  Working = 'working',
  Saved = 'saved',
  Failed = 'failed',
}

enum PasskeyPromptIcon {
  Close = 'close',
  Check = 'check',
  Alert = 'alert',
}

enum PasskeyPromptTone {
  Working = 'working',
  Success = 'success',
  Warning = 'warning',
}

type PasskeyPromptMessage = {
  key: BrowserMessageKey
  substitution: string
}

type PasskeyPromptStatus = {
  tone: PasskeyPromptTone
  text: string
}

export type PasskeyPromptOpenArgs = {
  request: PasskeyPromptRequest
  unlock: PasskeyPromptUnlock
}

type PasskeyPromptPanelArgs = {
  request: PasskeyPromptRequest
  unlock: PasskeyPromptUnlock
  /** Closes the card once the ceremony no longer needs an answer. */
  onClose: () => void
}

const SAVED_CARD_MS = 3_000

const UNAVAILABLE_MESSAGES: Record<
  WebsitePasskeyUnavailableReason,
  BrowserMessageKey
> = {
  [WebsitePasskeyUnavailableReason.NoMatch]:
    BROWSER_MESSAGE_KEYS.PasskeyNoMatch,
  [WebsitePasskeyUnavailableReason.Locked]: BROWSER_MESSAGE_KEYS.PasskeyLocked,
  [WebsitePasskeyUnavailableReason.NoVault]:
    BROWSER_MESSAGE_KEYS.PasskeyNoVault,
  [WebsitePasskeyUnavailableReason.CheckFailed]:
    BROWSER_MESSAGE_KEYS.PasskeyCheckFailed,
}

const DISMISSED: PasskeyPromptChoice = {
  kind: PasskeyPromptChoiceKind.Dismissed,
}
const BROWSER_FALLBACK: PasskeyPromptChoice = {
  kind: PasskeyPromptChoiceKind.BrowserFallback,
}

function selected(option: PasskeyOption): PasskeyPromptChoice {
  return { kind: PasskeyPromptChoiceKind.Selected, option }
}

const ICON_PATHS: Record<PasskeyPromptIcon, string[]> = {
  [PasskeyPromptIcon.Close]: ['M18 6 6 18', 'm6 6 12 12'],
  [PasskeyPromptIcon.Check]: ['M20 6 9 17l-5-5'],
  [PasskeyPromptIcon.Alert]: [
    'M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20Z',
    'M12 8v4',
    'M12 16h.01',
  ],
}

const PASSKEY_PROMPT_STYLES = `
    :host {
      all: initial;
      position: fixed;
      z-index: 2147483647;
      top: 18px;
      right: 18px;
      filter: drop-shadow(0 12px 24px rgb(0 0 0 / 22%));
    }
    ${IN_PAGE_SURFACE_THEME}
    [hidden] { display: none !important; }
    .panel {
      box-sizing: border-box;
      position: relative;
      isolation: isolate;
      width: min(340px, calc(100vw - 36px));
      max-height: calc(100dvh - 36px);
      overflow-y: auto;
      display: grid;
      gap: 14px;
      padding: 14px 16px 18px;
      border-radius: 14px;
      background: var(--nk-card);
      color: var(--nk-fg);
      font: 400 13px/1.4 var(--workspace-ui-font);
      animation: nk-enter 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
    }
    .panel:focus { outline: none; }
    @keyframes nk-enter { from { opacity: 0; transform: translateY(-6px); } }
    @keyframes nk-pulse { 50% { opacity: .35; transform: scale(.8); } }
    .toolbar {
      display: grid;
      grid-template-columns: auto 1fr auto;
      align-items: center;
      gap: 8px;
      margin: 0 -2px;
      padding-bottom: 2px;
    }
    .mark { display: block; width: 22px; height: 22px; object-fit: contain; }
    .step-label, .field-label {
      margin: 0;
      padding: 0;
      color: var(--nk-muted);
      font: 500 12px/1.4 var(--workspace-ui-font);
    }
    .icon-button {
      appearance: none;
      display: grid;
      place-items: center;
      width: 28px;
      height: 28px;
      padding: 0;
      border: 0;
      border-radius: 8px;
      background: transparent;
      color: var(--nk-muted);
      cursor: pointer;
    }
    .icon-button:hover { background: var(--nk-raised); color: var(--nk-fg); }
    .icon-button svg { width: 15px; height: 15px; }
    h1 {
      margin: 2px 0 0;
      font-size: 17px;
      font-weight: 600;
      letter-spacing: -0.01em;
      line-height: 1.25;
      overflow-wrap: anywhere;
    }
    .body { display: grid; gap: 14px; }
    .site-row {
      display: flex;
      align-items: center;
      gap: 7px;
      margin: 0;
      padding: 8px 10px;
      background: var(--nk-bg);
      border-radius: 8px;
      font: 500 12px/1.4 var(--nk-mono);
      overflow-wrap: anywhere;
    }
    .site-row::before {
      content: '';
      flex: none;
      width: 6px;
      height: 6px;
      border-radius: 50%;
      background: var(--nk-success);
    }
    .field { display: grid; gap: 6px; min-width: 0; margin: 0; padding: 0; border: 0; }
    legend.field-label { margin-bottom: 6px; }
    .field-value { margin: 0; font-size: 14px; font-weight: 500; overflow-wrap: anywhere; }
    .choices { display: grid; gap: 6px; }
    .vault-option {
      display: flex;
      align-items: center;
      gap: 10px;
      min-height: 40px;
      padding: 0 12px;
      background: var(--nk-bg);
      border-radius: 8px;
      cursor: pointer;
    }
    .vault-option:hover { background: var(--workspace-hover); }
    .vault-option:has(input:checked) { background: var(--nk-raised); }
    .vault-option:has(input:focus-visible) {
      background: var(--workspace-focus-fill);
      color: var(--workspace-focus-ink);
      forced-color-adjust: none;
    }
    .vault-option input {
      appearance: none;
      flex: none;
      width: 14px;
      height: 14px;
      margin: 0;
      border-radius: 50%;
      display: grid;
      place-content: center;
      border: 0;
      background: var(--workspace-bubble);
      cursor: pointer;
    }
    .vault-option input:checked {
      background: var(--nk-primary);
    }
    .vault-option input:checked::before {
      content: '';
      width: 9px;
      height: 7px;
      background: var(--nk-primary-fg);
      clip-path: polygon(0 49%, 15% 32%, 40% 60%, 82% 1%, 100% 17%, 42% 100%);
    }
    .vault-option input:focus-visible { outline: none; }
    .vault-name, .account-name, .account-detail {
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .vault-name { font-weight: 600; }
    .account-option {
      appearance: none;
      display: grid;
      grid-template-columns: auto 1fr;
      align-items: center;
      gap: 10px;
      width: 100%;
      min-height: 50px;
      padding: 8px 10px;
      border: 0;
      border-radius: 8px;
      background: var(--nk-bg);
      color: var(--nk-fg);
      font: inherit;
      text-align: left;
      cursor: pointer;
    }
    .account-option:hover { background: var(--nk-raised); }
    .account-option:focus-visible .account-detail { color: inherit; }
    .avatar {
      display: grid;
      place-items: center;
      width: 30px;
      height: 30px;
      background: var(--workspace-bubble);
      color: var(--nk-fg);
      border-radius: 8px;
      font: 600 12px/1 var(--workspace-ui-font);
      text-transform: uppercase;
    }
    .account-copy { display: grid; gap: 2px; min-width: 0; }
    .account-name { font-size: 13.5px; font-weight: 600; }
    .account-detail { color: var(--nk-muted); font: 400 11px/1.3 var(--nk-mono); }
    .actions { display: grid; gap: 10px; }
    .primary-button {
      appearance: none;
      min-height: 40px;
      padding: 9px 12px;
      border: 0;
      border-radius: 8px;
      background: var(--nk-primary);
      color: var(--nk-primary-fg);
      cursor: pointer;
      font: 600 13px/1.2 var(--workspace-ui-font);
    }
    .primary-button:hover { background: color-mix(in oklab, var(--nk-primary) 88%, var(--nk-primary-fg)); }
    .text-button {
      appearance: none;
      width: fit-content;
      margin: 0 auto;
      padding: 4px 8px;
      border: 0;
      background: transparent;
      color: var(--nk-muted);
      cursor: pointer;
      font: 500 12px/1.2 var(--workspace-ui-font);
      text-decoration: underline;
      text-decoration-color: var(--nk-muted);
      text-underline-offset: 3px;
    }
    .text-button:hover { color: var(--nk-fg); text-decoration-color: var(--nk-fg); }
    .status {
      display: flex;
      align-items: flex-start;
      gap: 10px;
      margin: 0;
      padding: 10px 11px;
      border-radius: 8px;
      background: var(--nk-bg);
      line-height: 1.45;
      overflow-wrap: anywhere;
    }
    .status[data-tone='success'] { background: color-mix(in srgb, var(--nk-success) 10%, var(--nk-card)); }
    .status[data-tone='warning'] { background: color-mix(in srgb, var(--nk-warning) 10%, var(--nk-card)); }
    .status-mark { flex: none; width: 16px; height: 16px; margin-top: 1px; }
    .status[data-tone='working'] .status-mark {
      background: radial-gradient(circle, var(--nk-muted) 4px, transparent 4.5px);
      animation: nk-pulse 1.2s ease-in-out infinite;
    }
    .status[data-tone='success'] .status-mark { color: var(--nk-success); }
    .status[data-tone='warning'] .status-mark { color: var(--nk-warning); }
    @media (forced-colors: active) {
      .vault-option input { forced-color-adjust: none; background: GrayText; }
      .vault-option input:checked { background: CanvasText; }
      .vault-option input:checked::before { background: Canvas; }
    }
    @media (prefers-reduced-motion: reduce) {
      .panel, .status[data-tone='working'] .status-mark { animation: none; }
    }
  `

function translate(key: BrowserMessageKey): string {
  return chrome.i18n.getMessage(key)
}

function translateWith({ key, substitution }: PasskeyPromptMessage): string {
  return chrome.i18n.getMessage(key, substitution)
}

/** `classed('panel')('section')`: an element carrying one style class. */
function classed(className: string) {
  return <K extends keyof HTMLElementTagNameMap>(
    tag: K,
  ): HTMLElementTagNameMap[K] => {
    const node = document.createElement(tag)
    node.className = className
    return node
  }
}

/** A 24-unit Lucide stroke icon. */
function icon(kind: PasskeyPromptIcon): SVGSVGElement {
  const namespace = 'http://www.w3.org/2000/svg'
  const svg = document.createElementNS(namespace, 'svg')
  svg.setAttribute('viewBox', '0 0 24 24')
  svg.setAttribute('fill', 'none')
  svg.setAttribute('stroke', 'currentColor')
  svg.setAttribute('stroke-width', '2')
  svg.setAttribute('stroke-linecap', 'round')
  svg.setAttribute('stroke-linejoin', 'round')
  svg.setAttribute('aria-hidden', 'true')
  for (const d of ICON_PATHS[kind]) {
    const path = document.createElementNS(namespace, 'path')
    path.setAttribute('d', d)
    svg.append(path)
  }
  return svg
}

/** The card's content and its states; the page mount stays separate. */
export class PasskeyPromptPanel {
  readonly element = classed('panel')('section')
  readonly choice: Promise<PasskeyPromptChoice>
  private readonly resolveChoice: (choice: PasskeyPromptChoice) => void
  private readonly title = document.createElement('h1')
  private readonly body = classed('body')('div')
  private readonly closeButton = classed('icon-button')('button')
  private state = PasskeyPromptState.Choosing
  private offer: PasskeyOffer
  /** Coming back to the page after unlocking Nook asks Nook again. */
  private readonly onVisible = (): void => {
    if (
      document.visibilityState === 'visible' &&
      this.state === PasskeyPromptState.Unlocking
    ) {
      void this.lookupAgain()
    }
  }

  constructor(private readonly args: PasskeyPromptPanelArgs) {
    this.offer = {
      options: args.request.options,
      ...(args.request.unavailable
        ? { unavailable: args.request.unavailable }
        : {}),
    }
    let resolveChoice: (choice: PasskeyPromptChoice) => void = () => {}
    this.choice = new Promise((resolve) => {
      resolveChoice = resolve
    })
    this.resolveChoice = resolveChoice
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-modal', 'false')
    this.element.setAttribute('aria-labelledby', 'nook-passkey-title')
    this.element.tabIndex = -1
    this.title.id = 'nook-passkey-title'
    this.element.append(this.toolbar(), this.title, this.body)
    document.addEventListener('visibilitychange', this.onVisible)
    this.showChoices()
  }

  /** Stops listening to the page once the card is gone. */
  dispose(): void {
    document.removeEventListener('visibilitychange', this.onVisible)
  }

  get creating(): boolean {
    return this.args.request.ceremony === WebsitePasskeyCeremony.Create
  }

  /** Escape and the close button: decline while choosing, else close. */
  dismiss(): void {
    switch (this.state) {
      case PasskeyPromptState.Choosing:
      case PasskeyPromptState.Unlocking:
      case PasskeyPromptState.Checking:
        this.resolveChoice(DISMISSED)
        return
      case PasskeyPromptState.Working:
        return
      case PasskeyPromptState.Saved:
      case PasskeyPromptState.Failed:
        this.args.onClose()
    }
  }

  focusFirst(): void {
    const target = this.body.querySelector<HTMLElement>(
      '.primary-button, .account-option',
    )
    const focusTarget = target ? target : this.element
    focusTarget.focus()
  }

  showWorking(): void {
    this.state = PasskeyPromptState.Working
    this.closeButton.hidden = true
    const status: PasskeyPromptStatus = {
      tone: PasskeyPromptTone.Working,
      text: translate(
        this.creating
          ? BROWSER_MESSAGE_KEYS.PasskeySaving
          : BROWSER_MESSAGE_KEYS.PasskeySigningIn,
      ),
    }
    this.showStatus(status)
  }

  showSaved(vaultName: string): void {
    this.state = PasskeyPromptState.Saved
    this.closeButton.hidden = false
    this.title.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeySavedTitle)
    const detail: PasskeyPromptMessage = {
      key: BROWSER_MESSAGE_KEYS.PasskeySavedDetail,
      substitution: vaultName,
    }
    const status: PasskeyPromptStatus = {
      tone: PasskeyPromptTone.Success,
      text: translateWith(detail),
    }
    this.showStatus(status)
  }

  showFailed(): void {
    this.state = PasskeyPromptState.Failed
    this.closeButton.hidden = false
    const status: PasskeyPromptStatus = {
      tone: PasskeyPromptTone.Warning,
      text: translate(
        this.creating
          ? BROWSER_MESSAGE_KEYS.PasskeySaveFailed
          : BROWSER_MESSAGE_KEYS.PasskeyUseFailed,
      ),
    }
    this.showStatus(status)
    this.closeButton.focus()
  }

  private toolbar(): HTMLElement {
    const toolbar = classed('toolbar')('header')
    const mark = classed('mark')('img')
    mark.src = chrome.runtime.getURL('icons/nook.png')
    mark.alt = ''
    mark.width = 22
    mark.height = 22
    const label = classed('step-label')('p')
    label.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyLabel)
    this.closeButton.type = 'button'
    this.closeButton.setAttribute(
      'aria-label',
      translate(BROWSER_MESSAGE_KEYS.PasskeyClose),
    )
    this.closeButton.append(icon(PasskeyPromptIcon.Close))
    this.closeButton.addEventListener('click', () => this.dismiss())
    toolbar.append(mark, label, this.closeButton)
    return toolbar
  }

  private siteRow(): HTMLElement {
    const row = classed('site-row')('p')
    row.textContent = this.args.request.site
    return row
  }

  private showChoices(): void {
    const { request } = this.args
    const title: PasskeyPromptMessage = {
      key: this.creating
        ? BROWSER_MESSAGE_KEYS.PasskeySaveTitle
        : BROWSER_MESSAGE_KEYS.PasskeyUseTitle,
      substitution: request.siteName,
    }
    this.title.textContent = translateWith(title)
    const { unavailable } = this.offer
    if (unavailable) {
      this.body.replaceChildren(
        this.siteRow(),
        ...this.unavailableChoices(unavailable),
      )
      return
    }
    const choices = this.creating ? this.saveChoices() : this.accountChoices()
    const browser = classed('text-button')('button')
    browser.type = 'button'
    browser.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyUseBrowser)
    browser.addEventListener('click', () =>
      this.resolveChoice(BROWSER_FALLBACK),
    )
    this.body.replaceChildren(this.siteRow(), ...choices, browser)
  }

  /**
   * Nothing Nook can offer: say why. A locked Nook offers to unlock it;
   * otherwise the person may hand the request to the browser. Nook never
   * does that on its own.
   */
  private unavailableChoices(
    reason: WebsitePasskeyUnavailableReason,
  ): HTMLElement[] {
    const notice: PasskeyPromptStatus = {
      tone: PasskeyPromptTone.Warning,
      text: translate(UNAVAILABLE_MESSAGES[reason]),
    }
    if (reason === WebsitePasskeyUnavailableReason.Locked) {
      const unlock = classed('primary-button')('button')
      unlock.type = 'button'
      unlock.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyUnlockAction)
      unlock.addEventListener('click', () => {
        unlock.disabled = true
        void this.args.unlock.open().then(
          () => this.showUnlocking(),
          () => {
            unlock.disabled = false
          },
        )
      })
      return [this.statusElement(notice), unlock]
    }
    const another = classed('primary-button')('button')
    another.type = 'button'
    another.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyUseAnother)
    another.addEventListener('click', () =>
      this.resolveChoice(BROWSER_FALLBACK),
    )
    return [this.statusElement(notice), another]
  }

  /** Nook is open elsewhere: say where, and ask again on return. */
  private showUnlocking(): void {
    this.state = PasskeyPromptState.Unlocking
    const notice: PasskeyPromptStatus = {
      tone: PasskeyPromptTone.Warning,
      text: translate(BROWSER_MESSAGE_KEYS.PasskeyUnlockWaiting),
    }
    const resume = classed('primary-button')('button')
    resume.type = 'button'
    resume.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyContinueAction)
    resume.addEventListener('click', () => void this.lookupAgain())
    const focusInside = this.element.contains(document.activeElement)
    this.body.replaceChildren(
      this.siteRow(),
      this.statusElement(notice),
      resume,
    )
    if (focusInside) resume.focus()
  }

  /** Asks Nook again what it can offer, then shows that. */
  private async lookupAgain(): Promise<void> {
    if (this.state !== PasskeyPromptState.Unlocking) return
    this.state = PasskeyPromptState.Checking
    const status: PasskeyPromptStatus = {
      tone: PasskeyPromptTone.Working,
      text: translate(BROWSER_MESSAGE_KEYS.PasskeyChecking),
    }
    this.showStatus(status)
    const lookup = await this.args.unlock.lookup()
    if (this.state !== PasskeyPromptState.Checking) return
    switch (lookup.kind) {
      case PasskeyLookupKind.Declined:
        this.resolveChoice(DISMISSED)
        return
      case PasskeyLookupKind.Offer:
        this.offer = lookup.offer
        this.state = PasskeyPromptState.Choosing
        this.showChoices()
        this.focusFirst()
    }
  }

  /** Registration: who the site is saving, where it goes, one Save. */
  private saveChoices(): HTMLElement[] {
    const { request } = this.args
    const { options } = this.offer
    const fields: HTMLElement[] = []
    if (request.userName) {
      const account = classed('field')('div')
      const label = classed('field-label')('p')
      label.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyAccountLabel)
      const value = classed('field-value')('p')
      value.textContent = request.userName
      account.append(label, value)
      fields.push(account)
    }
    const vaults = classed('field')('fieldset')
    const legend = classed('field-label')('legend')
    legend.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeySaveToLabel)
    const list = classed('choices')('div')
    const radios = options.map((option) => {
      const row = classed('vault-option')('label')
      const radio = document.createElement('input')
      radio.type = 'radio'
      radio.name = 'nook-passkey-vault'
      radio.checked = option === options[0]
      const name = classed('vault-name')('span')
      name.textContent = option.vaultName
      row.append(radio, name)
      list.append(row)
      return radio
    })
    vaults.append(legend, list)
    const save = classed('primary-button')('button')
    save.type = 'button'
    save.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeySaveAction)
    save.addEventListener('click', () => {
      const index = radios.findIndex((radio) => radio.checked)
      const option = options[index < 0 ? 0 : index]
      if (option) this.resolveChoice(selected(option))
    })
    return [...fields, vaults, save]
  }

  /** Assertion: one row per account; choosing a row is the consent. */
  private accountChoices(): HTMLElement[] {
    const label = classed('field-label')('p')
    label.textContent = translate(BROWSER_MESSAGE_KEYS.PasskeyChooseAccount)
    const list = classed('choices')('div')
    for (const option of this.offer.options) {
      const account = option.account
      const name = account
        ? account.userDisplayName || account.userName
        : option.vaultName
      const button = classed('account-option')('button')
      button.type = 'button'
      const avatar = classed('avatar')('span')
      avatar.setAttribute('aria-hidden', 'true')
      avatar.textContent = Array.from(name).slice(0, 1).join('')
      const copy = classed('account-copy')('span')
      const primary = classed('account-name')('span')
      primary.textContent = name
      const detail = classed('account-detail')('span')
      detail.textContent =
        account && account.userName !== name
          ? `${account.userName} · ${option.vaultName}`
          : option.vaultName
      copy.append(primary, detail)
      button.append(avatar, copy)
      button.addEventListener('click', () =>
        this.resolveChoice(selected(option)),
      )
      list.append(button)
    }
    const field = classed('field')('div')
    field.append(label, list)
    return [field]
  }

  private statusElement({ tone, text }: PasskeyPromptStatus): HTMLElement {
    const status = classed('status')('p')
    status.dataset.tone = tone
    status.setAttribute('role', 'status')
    const mark = classed('status-mark')('span')
    switch (tone) {
      case PasskeyPromptTone.Success:
        mark.append(icon(PasskeyPromptIcon.Check))
        break
      case PasskeyPromptTone.Warning:
        mark.append(icon(PasskeyPromptIcon.Alert))
        break
      case PasskeyPromptTone.Working:
        break
    }
    const copy = document.createElement('span')
    copy.textContent = text
    status.append(mark, copy)
    return status
  }

  private showStatus(status: PasskeyPromptStatus): void {
    const focusInside = this.element.contains(document.activeElement)
    this.body.replaceChildren(this.siteRow(), this.statusElement(status))
    if (focusInside) this.element.focus()
  }
}

/**
 * Mounts the card in a closed shadow root at the top-right of the page. The
 * Pilot steps aside while the card is up, since they share that corner.
 */
export class PasskeyPrompt {
  private readonly host = document.createElement('aside')
  private readonly panel: PasskeyPromptPanel
  private readonly pilot = document.getElementById(WIDGET_HOST_ID)
  private readonly closeTimers: ReturnType<typeof setTimeout>[] = []

  private constructor({ request, unlock }: PasskeyPromptOpenArgs) {
    const panelArgs: PasskeyPromptPanelArgs = {
      request,
      unlock,
      onClose: () => this.close(),
    }
    this.panel = new PasskeyPromptPanel(panelArgs)
    this.host.setAttribute(
      'aria-label',
      translate(BROWSER_MESSAGE_KEYS.PasskeyPromptLabel),
    )
    this.host.addEventListener('keydown', (event) => {
      if (event.key !== 'Escape') return
      event.stopPropagation()
      this.panel.dismiss()
    })
    const shadowInit: ShadowRootInit = { mode: 'closed' }
    const shadow = this.host.attachShadow(shadowInit)
    const style = document.createElement('style')
    style.textContent = PASSKEY_PROMPT_STYLES
    shadow.append(style, this.panel.element)
  }

  static open(args: PasskeyPromptOpenArgs): PasskeyPrompt {
    const prompt = new PasskeyPrompt(args)
    prompt.pilot?.style.setProperty('visibility', 'hidden')
    document.documentElement.append(prompt.host)
    prompt.panel.focusFirst()
    return prompt
  }

  get choice(): Promise<PasskeyPromptChoice> {
    return this.panel.choice
  }

  showWorking(): void {
    this.panel.showWorking()
  }

  /** Confirms the save, then leaves on its own. */
  showSaved(vaultName: string): void {
    this.panel.showSaved(vaultName)
    this.closeTimers.push(setTimeout(() => this.close(), SAVED_CARD_MS))
  }

  /** Stays until the user closes it, so a failure is never silent. */
  showFailed(): void {
    this.panel.showFailed()
  }

  close(): void {
    for (const timer of this.closeTimers) clearTimeout(timer)
    this.panel.dispose()
    this.host.remove()
    this.pilot?.style.removeProperty('visibility')
  }
}
