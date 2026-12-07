import { Effect } from 'effect'
import {
  canOfferExtensionInstallation,
  COMPACT_VIEWPORT,
} from '../../../nook-web-shared/src/vault-app/lib/extension/installation-environment'
import { LANDING_MESSAGE_KEYS } from './generated-message-keys'
import './shell-and-hero.css'
import './vault-visual.css'
import './product-sections.css'
import './responsive.css'
import { landingMessages } from './messages.js'
import { replaceWithSafeTranslationHtml } from './translation-html.js'
import {
  GitHubStarsCacheLookupKind,
  GitHubStarsStateKind,
  githubStarsNotLoaded,
  loadedGitHubStars,
  readCachedGitHubStarCount,
} from './github-stars-state'
import {
  ExtensionMetadataStateKind,
  loadedExtensionMetadata,
  loadingExtensionMetadata,
  unavailableExtensionMetadata,
} from './extension-metadata-state'
import {
  LandingLocale as LandingLocaleEnum,
  localizeLandingStructuredData,
} from './structured-data'

/** @typedef {import('./structured-data').LandingLocale} LandingLocale */
/** @typedef {'dark' | 'light'} LandingTheme */
/** @typedef {{ schema_version: 2, channel: 'production', version: string, extension_id: string, install_url: string, install_method: 'chrome_web_store' } | { schema_version: 2, channel: string, version: string, extension_id: string, install_url: string, download_url: string, install_method: 'manual_zip' }} ExtensionMetadata */

class LandingDocument {
  /**
   * @param {string} selector
   * @returns {HTMLElement}
   */
  static element(selector) {
    const element = document.querySelector(selector)
    if (!(element instanceof HTMLElement)) {
      throw new Error(`Landing element is unavailable: ${selector}`)
    }
    return element
  }

  /**
   * @param {string} selector
   * @returns {HTMLAnchorElement}
   */
  static anchor(selector) {
    const element = document.querySelector(selector)
    if (!(element instanceof HTMLAnchorElement)) {
      throw new Error(`Landing link is unavailable: ${selector}`)
    }
    return element
  }

  /**
   * @param {string} selector
   * @returns {HTMLElement[]}
   */
  static elements(selector) {
    const elements = Array.from(document.querySelectorAll(selector))
    if (!elements.every((element) => element instanceof HTMLElement)) {
      throw new Error(`Landing elements have an invalid type: ${selector}`)
    }
    return elements
  }

  /** @returns {LandingLocale} */
  static locale() {
    const locale = document.documentElement.lang
    if (locale === LandingLocaleEnum.English) return LandingLocaleEnum.English
    if (locale === LandingLocaleEnum.Russian) return LandingLocaleEnum.Russian
    throw new Error('Invalid landing locale.')
  }

  /**
   * @param {{ messages: Record<string, string>, key: string }} request
   */
  static message(request) {
    const { messages, key } = request
    const message = messages[key]
    if (!message) throw new Error(`Landing message is unavailable: ${key}`)
    return message
  }
}

const cryptoTerms = LandingDocument.elements('.crypto-term')
const readoutCode = LandingDocument.element('.readout-code')
const readoutTitle = LandingDocument.element('.readout-title')
const readoutDetail = LandingDocument.element('.readout-detail')
const themeToggle = LandingDocument.element('.theme-toggle')
const compactViewport = matchMedia(COMPACT_VIEWPORT)
const extensionPromotions = LandingDocument.elements(
  '#browser-extension, a[href="#browser-extension"]',
)
const extensionInstallAction = LandingDocument.anchor(
  '.extension-install-action',
)
const extensionInstallStatus = LandingDocument.element(
  '.extension-install-status',
)
const extensionStoreNote = LandingDocument.element('.extension-store-note')
const extensionManual = LandingDocument.element('.extension-manual')
const githubStarsLink = LandingDocument.anchor('.github-stars')
const githubStarsCount = LandingDocument.element('.github-stars-count')
const landingColorScheme = matchMedia('(prefers-color-scheme: dark)')
/** @type {import('./extension-metadata-state').ExtensionMetadataState<ExtensionMetadata>} */
let extensionMetadataState = loadingExtensionMetadata()
let githubStarsState = githubStarsNotLoaded()
let followsSystemTheme = false

/** @param {HTMLElement} term */
function selectCryptoTerm(term) {
  for (const candidate of cryptoTerms) {
    const selected = candidate === term
    candidate.classList.toggle('is-active', selected)
    candidate.setAttribute('aria-pressed', String(selected))
  }
  const code = term.dataset.code
  const detail = term.dataset.detail
  if (!code || !detail) throw new Error('Landing term metadata is unavailable.')
  readoutCode.textContent = code
  readoutTitle.textContent = term.textContent.trim()
  readoutDetail.textContent = detail
}

/** @returns {LandingLocale} */
function resolveLandingLocale() {
  try {
    const savedLocale = localStorage.getItem('nook_locale')
    if (savedLocale === LandingLocaleEnum.English)
      return LandingLocaleEnum.English
    if (savedLocale === LandingLocaleEnum.Russian)
      return LandingLocaleEnum.Russian
  } catch {
    // Browser storage may be unavailable in privacy-restricted contexts.
  }

  const browserLanguages = [
    ...((v) => (v ? v : []))(navigator.languages),
    navigator.language,
  ]
  for (const language of browserLanguages) {
    const baseLanguage = language?.toLowerCase().split('-')[0]
    if (baseLanguage === LandingLocaleEnum.English)
      return LandingLocaleEnum.English
    if (baseLanguage === LandingLocaleEnum.Russian)
      return LandingLocaleEnum.Russian
  }
  return LandingLocaleEnum.English
}

/**
 * @param {unknown} metadata
 * @returns {ExtensionMetadata}
 */
function validateExtensionMetadata(metadata) {
  if (
    !metadata ||
    typeof metadata !== 'object' ||
    !('schema_version' in metadata) ||
    metadata.schema_version !== 2 ||
    !('channel' in metadata) ||
    typeof metadata.channel !== 'string' ||
    !('version' in metadata) ||
    typeof metadata.version !== 'string' ||
    !('extension_id' in metadata) ||
    typeof metadata.extension_id !== 'string' ||
    !('install_url' in metadata) ||
    typeof metadata.install_url !== 'string' ||
    !('install_method' in metadata) ||
    (metadata.install_method !== 'chrome_web_store' &&
      metadata.install_method !== 'manual_zip') ||
    !/^[a-p]{32}$/.test(metadata.extension_id)
  ) {
    throw new Error('Invalid extension deployment metadata.')
  }

  const installUrl = new URL(metadata.install_url)
  if (metadata.channel === 'production') {
    const expectedStoreUrl = `https://chromewebstore.google.com/detail/${metadata.extension_id}`
    if (
      metadata.install_method !== 'chrome_web_store' ||
      installUrl.toString() !== expectedStoreUrl
    ) {
      throw new Error('Invalid Chrome Web Store installation target.')
    }
    return {
      schema_version: 2,
      channel: 'production',
      version: metadata.version,
      extension_id: metadata.extension_id,
      install_url: metadata.install_url,
      install_method: 'chrome_web_store',
    }
  } else {
    if (
      !('download_url' in metadata) ||
      typeof metadata.download_url !== 'string'
    ) {
      throw new Error('Invalid manual extension installation target.')
    }
    const downloadUrl = new URL(metadata.download_url)
    if (
      metadata.install_method !== 'manual_zip' ||
      installUrl.toString() !== downloadUrl.toString() ||
      downloadUrl.origin !== location.origin
    ) {
      throw new Error('Invalid manual extension installation target.')
    }
    return {
      schema_version: 2,
      channel: metadata.channel,
      version: metadata.version,
      extension_id: metadata.extension_id,
      install_url: metadata.install_url,
      download_url: metadata.download_url,
      install_method: 'manual_zip',
    }
  }
}

/** @param {LandingLocale} [locale] */
function updateExtensionInstallState(locale = LandingDocument.locale()) {
  const messages = landingMessages[locale]
  if (extensionMetadataState.kind === ExtensionMetadataStateKind.Unavailable) {
    extensionInstallStatus.textContent =
      messages[LANDING_MESSAGE_KEYS.ExtensionUnavailable]
    extensionInstallAction.hidden = true
    extensionStoreNote.hidden = true
    extensionManual.hidden = true
    return
  }
  if (extensionMetadataState.kind === ExtensionMetadataStateKind.Loading) {
    extensionInstallStatus.textContent =
      messages[LANDING_MESSAGE_KEYS.ExtensionLoading]
    return
  }

  const extensionMetadata = extensionMetadataState.metadata
  const storeInstall = extensionMetadata.install_method === 'chrome_web_store'
  const actionKey = storeInstall
    ? LANDING_MESSAGE_KEYS.ExtensionAddStore
    : LANDING_MESSAGE_KEYS.ExtensionDownloadZip
  extensionInstallAction.dataset.i18n = actionKey
  extensionInstallAction.textContent = messages[actionKey]
  extensionInstallAction.href = extensionMetadata.install_url
  extensionInstallAction.target = storeInstall ? '_blank' : ''
  extensionInstallAction.toggleAttribute('download', !storeInstall)
  extensionInstallAction.hidden = false
  extensionStoreNote.hidden = !storeInstall
  extensionManual.hidden = storeInstall
  extensionInstallStatus.textContent = `${messages[LANDING_MESSAGE_KEYS.ExtensionChannel]}: ${extensionMetadata.channel} · ${messages[LANDING_MESSAGE_KEYS.ExtensionVersion]}: ${extensionMetadata.version}`
}

let extensionMetadataRequested = false

function updateExtensionPromotions() {
  /** @type {import('../../../nook-web-shared/src/vault-app/lib/extension/installation-environment').ExtensionInstallContext} */
  const context = { environment: navigator, compact: compactViewport.matches }
  const offer = canOfferExtensionInstallation(context)
  for (const element of extensionPromotions) element.hidden = !offer
  if (offer && !extensionMetadataRequested) {
    extensionMetadataRequested = true
    void loadExtensionMetadata()
  }
}

async function loadExtensionMetadata() {
  try {
    const response = await fetch('./downloads/extension.json', {
      cache: 'no-store',
      headers: { Accept: 'application/json' },
    })
    if (!response.ok) throw new Error('Extension metadata unavailable.')
    extensionMetadataState = loadedExtensionMetadata(
      validateExtensionMetadata(await response.json()),
    )
  } catch {
    extensionMetadataState = unavailableExtensionMetadata()
  }
  updateExtensionInstallState()
}

/** @param {LandingLocale} [locale] */
function updateGitHubStars(locale = LandingDocument.locale()) {
  const messages = landingMessages[locale]
  if (githubStarsState.kind === GitHubStarsStateKind.NotLoaded) {
    githubStarsCount.textContent = '—'
    githubStarsLink.setAttribute(
      'aria-label',
      messages[LANDING_MESSAGE_KEYS.GithubLinkLabel],
    )
    return
  }

  githubStarsCount.textContent = new Intl.NumberFormat(locale, {
    notation: 'compact',
    maximumFractionDigits: 1,
  }).format(githubStarsState.count)
  githubStarsLink.setAttribute(
    'aria-label',
    `${messages[LANDING_MESSAGE_KEYS.GithubLinkLabel]} · ${messages[LANDING_MESSAGE_KEYS.GithubStarsLabel]}: ${new Intl.NumberFormat(locale).format(githubStarsState.count)}`,
  )
}

async function loadGitHubStars() {
  const cached = readCachedGitHubStarCount(localStorage)
  if (cached.kind === GitHubStarsCacheLookupKind.Found) {
    githubStarsState = loadedGitHubStars(cached.count)
    updateGitHubStars()
  }

  try {
    const response = await fetch(
      'https://api.github.com/repos/meta-secret/nook',
      {
        headers: {
          Accept: 'application/vnd.github+json',
          'X-GitHub-Api-Version': '2022-11-28',
        },
      },
    )
    if (!response.ok) throw new Error('GitHub repository unavailable.')
    /** @type {unknown} */
    const repository = await response.json()
    if (
      !repository ||
      typeof repository !== 'object' ||
      !('stargazers_count' in repository) ||
      typeof repository.stargazers_count !== 'number' ||
      !Number.isSafeInteger(repository.stargazers_count) ||
      repository.stargazers_count < 0
    ) {
      throw new Error('Invalid GitHub repository metadata.')
    }
    const starCount = repository.stargazers_count
    githubStarsState = loadedGitHubStars(starCount)
    try {
      localStorage.setItem(
        'nook_github_stars',
        JSON.stringify({
          count: starCount,
          updatedAt: Date.now(),
        }),
      )
    } catch {
      // The live count remains visible when persistence is unavailable.
    }
  } catch {
    // Keep the cached count or neutral placeholder when GitHub is offline.
  }
  updateGitHubStars()
}

/**
 * @param {LandingLocale} locale
 * @param {boolean} [persist]
 */
function applyLandingLocale(locale, persist = false) {
  const messages = landingMessages[locale]
  document.documentElement.lang = locale
  document.title = messages[LANDING_MESSAGE_KEYS.MetaTitle]
  LandingDocument.element('meta[name="description"]').setAttribute(
    'content',
    messages[LANDING_MESSAGE_KEYS.MetaDescription],
  )

  for (const element of LandingDocument.elements('[data-i18n]')) {
    const messageKey = element.dataset.i18n
    if (!messageKey) throw new Error('Landing message key is unavailable.')
    element.textContent = LandingDocument.message({ messages, key: messageKey })
  }
  for (const element of LandingDocument.elements('[data-i18n-html]')) {
    const messageKey = element.dataset.i18nHtml
    if (!messageKey) throw new Error('Landing HTML message key is unavailable.')
    replaceWithSafeTranslationHtml(
      element,
      LandingDocument.message({ messages, key: messageKey }),
    )
  }
  for (const element of LandingDocument.elements('[data-i18n-aria-label]')) {
    const messageKey = element.dataset.i18nAriaLabel
    if (!messageKey) throw new Error('Landing label key is unavailable.')
    element.setAttribute(
      'aria-label',
      LandingDocument.message({ messages, key: messageKey }),
    )
  }
  for (const term of cryptoTerms) {
    const messageKey = term.dataset.i18nDetail
    if (!messageKey) throw new Error('Landing detail key is unavailable.')
    term.dataset.detail = LandingDocument.message({ messages, key: messageKey })
  }
  for (const button of LandingDocument.elements('[data-locale]')) {
    button.setAttribute(
      'aria-pressed',
      String(button.dataset.locale === locale),
    )
  }
  const activeTerm = cryptoTerms.find((term) =>
    term.classList.contains('is-active'),
  )
  if (activeTerm) selectCryptoTerm(activeTerm)

  updateThemeToggleLabel(locale)
  updateExtensionInstallState(locale)
  updateGitHubStars(locale)

  const structuredDataElement = LandingDocument.element('#structured-data')
  const serialized = structuredDataElement.textContent
  if (typeof serialized !== 'string') {
    throw new Error('Incomplete landing structured data.')
  }
  structuredDataElement.textContent = Effect.runSync(
    localizeLandingStructuredData({
      serialized,
      description: messages[LANDING_MESSAGE_KEYS.MetaDescription],
      locale,
    }),
  )

  if (persist) {
    try {
      localStorage.setItem('nook_locale', locale)
    } catch {
      // The visible locale still changes when persistence is unavailable.
    }
  }
}

/** @param {LandingLocale} [locale] */
function updateThemeToggleLabel(locale = LandingDocument.locale()) {
  const messageKey =
    document.documentElement.dataset.theme === 'dark'
      ? LANDING_MESSAGE_KEYS.ThemeSwitchLight
      : LANDING_MESSAGE_KEYS.ThemeSwitchDark
  themeToggle.dataset.i18nAriaLabel = messageKey
  themeToggle.setAttribute('aria-label', landingMessages[locale][messageKey])
}

/**
 * @param {LandingTheme} theme
 * @param {boolean} [persist]
 */
function applyLandingTheme(theme, persist = false) {
  document.documentElement.dataset.theme = theme
  document.documentElement.classList.toggle('dark', theme === 'dark')
  updateThemeToggleLabel()
  if (persist) {
    followsSystemTheme = false
    try {
      localStorage.setItem('nook_color_mode', theme)
    } catch {
      // The visible theme still changes when persistence is unavailable.
    }
  }
}

try {
  const savedTheme = localStorage.getItem('nook_color_mode')
  followsSystemTheme = savedTheme === 'system'
} catch {
  // Keep the default when this origin cannot read browser storage.
}

applyLandingLocale(resolveLandingLocale())
compactViewport.addEventListener('change', updateExtensionPromotions)
updateExtensionPromotions()
void loadGitHubStars()

for (const button of LandingDocument.elements('[data-locale]')) {
  button.addEventListener('click', () => {
    const locale = button.dataset.locale
    if (locale === LandingLocaleEnum.English) {
      applyLandingLocale(LandingLocaleEnum.English, true)
      return
    }
    if (locale !== LandingLocaleEnum.Russian) {
      throw new Error('Invalid landing locale control.')
    }
    applyLandingLocale(LandingLocaleEnum.Russian, true)
  })
}

themeToggle.addEventListener('click', () => {
  const nextTheme =
    document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark'
  applyLandingTheme(nextTheme, true)
})

landingColorScheme.addEventListener('change', (event) => {
  if (followsSystemTheme) {
    applyLandingTheme(event.matches ? 'dark' : 'light')
  }
})

for (const term of cryptoTerms) {
  term.addEventListener('pointerenter', () => selectCryptoTerm(term))
  term.addEventListener('focus', () => selectCryptoTerm(term))
  term.addEventListener('click', () => selectCryptoTerm(term))
}

const siteHeader = LandingDocument.element('.site-header')
const menuToggle = LandingDocument.element('.menu-toggle')
const siteNav = LandingDocument.element('#site-nav')
siteHeader.setAttribute('data-menu-ready', '')

/** @param {boolean} open */
function setMenuOpen(open) {
  siteHeader.toggleAttribute('data-menu-open', open)
  menuToggle.setAttribute('aria-expanded', String(open))
}

menuToggle.addEventListener('click', () => {
  setMenuOpen(!siteHeader.hasAttribute('data-menu-open'))
})
siteNav.addEventListener('click', () => setMenuOpen(false))
document.addEventListener('pointerdown', (event) => {
  if (event.target instanceof Node && !siteHeader.contains(event.target)) {
    setMenuOpen(false)
  }
})
document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && siteHeader.hasAttribute('data-menu-open')) {
    setMenuOpen(false)
    menuToggle.focus()
  }
})
