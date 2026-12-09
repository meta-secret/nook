import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { z } from 'zod'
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

function missingKey(value: unknown): I18nKey | undefined {
  for (const path of Object.values(I18N_KEYS)) {
    let leaf: unknown = value
    for (const segment of path.split('.')) {
      if (!leaf || typeof leaf !== 'object' || Array.isArray(leaf)) return path
      leaf = Reflect.get(leaf, segment)
    }
    if (typeof leaf !== 'string') return path
  }
  return undefined
}

const fixtureCatalog = z.custom<Catalog<I18nKey>>(
  (value) => missingKey(value) === undefined,
  {
    error: (issue) =>
      `Missing or invalid fixture key ${missingKey(issue.input)}`,
  },
)

function fixture(language: NookAppLocaleParse): Catalog<I18nKey> {
  const locale = supported_app_locale_code(language)
  const document: unknown = JSON.parse(get_translation_catalog(locale))
  return fixtureCatalog.parse(document)
}

export const en = fixture(NookAppLocaleParse.English)
export const ru = fixture(NookAppLocaleParse.Russian)
