import {
  type ExtensionAppLocalePreferences,
  type NookAppLocale,
  type NookStoredLocale,
  extensionWasmRuntime,
} from './nook-wasm'

import {
  translate_extension_key,
  translate_extension_key_with_replacements,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'

import {
  I18N_KEYS,
  type I18nKey,
} from '../../../nook-web-shared/src/generated/i18n-keys'
import type { SiteSecretMessageKey } from '../../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'

export const NOOK_LOCALE_STORAGE_KEY = 'nook_locale'

export enum ExtensionTranslationRequestKind {
  Plain = 'plain',
  WithReplacements = 'with-replacements',
  /** A catalog key Rust selected, such as a This-site label. */
  Selected = 'selected',
  SelectedWithReplacements = 'selected-with-replacements',
}

export type ExtensionTranslationRequest =
  | {
      kind: ExtensionTranslationRequestKind.Plain
      key: I18nKey
    }
  | {
      kind: ExtensionTranslationRequestKind.WithReplacements
      key:
        | typeof I18N_KEYS.ExtensionLoginPickerDestination
        | typeof I18N_KEYS.ExtensionAuthenticatorPickerDestination
      replacements: { origin: string }
    }
  | {
      kind: ExtensionTranslationRequestKind.WithReplacements
      key:
        | typeof I18N_KEYS.DirectImportProtonPassComplete
        | typeof I18N_KEYS.ExtensionBitwardenCloudComplete
        | typeof I18N_KEYS.ExtensionCompanionItemCount
        | typeof I18N_KEYS.ExtensionCompanionIdentitySyncAwaiting
      replacements: { count: string }
    }
  | {
      kind: ExtensionTranslationRequestKind.WithReplacements
      key: typeof I18N_KEYS.ExtensionActionSiteEmpty
      replacements: { host: string }
    }
  | {
      kind: ExtensionTranslationRequestKind.WithReplacements
      key:
        | typeof I18N_KEYS.ExtensionActionFillLogin
        | typeof I18N_KEYS.ExtensionActionFillCodeFor
      replacements: { login: string; vault: string }
    }
  | {
      kind: ExtensionTranslationRequestKind.WithReplacements
      key: typeof I18N_KEYS.DirectImportProtonPassSkipped
      replacements: { duplicates: string; deleted: string; unsupported: string }
    }
  | {
      kind: ExtensionTranslationRequestKind.WithReplacements
      key: typeof I18N_KEYS.ExtensionBitwardenCloudSkipped
      replacements: {
        duplicates: string
        organization: string
        deleted: string
        unsupported: string
      }
    }
  | {
      kind: ExtensionTranslationRequestKind.Selected
      key: SiteSecretMessageKey
    }
  | {
      kind: ExtensionTranslationRequestKind.SelectedWithReplacements
      key: SiteSecretMessageKey
      replacements: { host: string }
    }
  | {
      kind: ExtensionTranslationRequestKind.SelectedWithReplacements
      key: SiteSecretMessageKey
      replacements: { login: string; vault: string }
    }

export type ExtensionI18n = {
  locale: NookAppLocale
  t: (request: ExtensionTranslationRequest) => string
}

/** Owns this browser host’s resources and interaction lifecycle. */
class ExtensionLocaleCatalog {
  constructor(private readonly browser: typeof globalThis) {}

  plainExtensionTranslation(key: I18nKey): ExtensionTranslationRequest {
    return { kind: ExtensionTranslationRequestKind.Plain, key }
  }

  private readSavedLocale(): NookStoredLocale {
    try {
      const value = this.browser.localStorage.getItem(NOOK_LOCALE_STORAGE_KEY)
      return value ? { kind: 'saved', value } : { kind: 'missing' }
    } catch {
      return { kind: 'missing' }
    }
  }

  private chromeUiLanguages(): string[] {
    try {
      const language = this.browser.chrome.i18n?.getUILanguage?.()
      return language ? [language] : []
    } catch {
      return []
    }
  }

  private navigatorLanguages(): string[] {
    if (!('navigator' in this.browser)) {
      return []
    }

    return [
      ...((v) => (v ? v : []))(this.browser.navigator.languages),
      this.browser.navigator.language,
    ].flatMap((language) => (typeof language === 'string' ? [language] : []))
  }

  async resolveExtensionLocale(): Promise<NookAppLocale> {
    const preferences: ExtensionAppLocalePreferences = {
      saved: this.readSavedLocale(),
      languages: [...this.chromeUiLanguages(), ...this.navigatorLanguages()],
    }
    return extensionWasmRuntime.selectExtensionAppLocale(preferences)
  }

  async initializeExtensionI18n(): Promise<ExtensionI18n> {
    const locale = await this.resolveExtensionLocale()

    if ('document' in this.browser) {
      this.browser.document.documentElement.lang = locale
    }

    return {
      locale,
      t(request) {
        if ('replacements' in request) {
          return translate_extension_key_with_replacements(
            locale,
            request.key,
            Object.keys(request.replacements),
            Object.values(request.replacements),
          )
        }
        return translate_extension_key(locale, request.key)
      },
    }
  }
}

export const extensionLocaleCatalog = new ExtensionLocaleCatalog(globalThis)
