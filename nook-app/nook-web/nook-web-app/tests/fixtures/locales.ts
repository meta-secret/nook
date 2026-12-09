import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  I18N_KEYS,
  type I18nKey,
} from '../../../nook-web-shared/src/generated/i18n-keys'
import {
  NookAppLocaleParse,
  get_translation_catalog,
  initSync,
  supported_app_locale_code,
} from '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js'

type FirstSegment<Path extends string> = Path extends `${infer First}.${string}`
  ? First
  : Path
type Catalog<Path extends string> = {
  [Segment in FirstSegment<Path>]: Segment extends Path
    ? string
    : Catalog<Path extends `${Segment}.${infer Rest}` ? Rest : never>
}

// Playwright loads fixtures in Node before opening a browser. Vitest's setup
// already initializes this module; wasm-bindgen reuses that instance.
const binary = resolve(
  dirname(fileURLToPath(import.meta.url)),
  '../../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm',
)
initSync({ module: readFileSync(binary) })

function isGroup(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && Boolean(value) && !Array.isArray(value)
}

function assertFixtureCatalog(
  value: unknown,
  locale: string,
): asserts value is Catalog<I18nKey> {
  for (const path of Object.values(I18N_KEYS)) {
    let leaf: unknown = value
    for (const segment of path.split('.')) {
      if (!isGroup(leaf))
        throw new Error(`Missing ${locale} fixture key ${path}`)
      leaf = leaf[segment]
    }
    if (typeof leaf !== 'string') {
      throw new Error(`Missing ${locale} fixture key ${path}`)
    }
  }
}

function fixture(language: NookAppLocaleParse): Catalog<I18nKey> {
  const locale = supported_app_locale_code(language)
  const document: unknown = JSON.parse(get_translation_catalog(locale))
  assertFixtureCatalog(document, locale)
  return document
}

export const en = fixture(NookAppLocaleParse.English)
export const ru = fixture(NookAppLocaleParse.Russian)
