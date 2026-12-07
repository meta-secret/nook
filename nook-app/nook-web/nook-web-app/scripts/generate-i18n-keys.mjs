import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises'
import { dirname, extname, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const generatorPath = fileURLToPath(import.meta.url)
const repositoryRoot = resolve(dirname(generatorPath), '../../../..')
const localeDirectory = resolve(
  repositoryRoot,
  'nook-app/nook-platform/nook-app-common/locales',
)
const typescriptOutput = resolve(
  repositoryRoot,
  'nook-app/nook-web/nook-web-shared/src/generated/i18n-keys.ts',
)
const bootstrapMessagesOutput = resolve(
  repositoryRoot,
  'nook-app/nook-web/nook-web-shared/src/generated/bootstrap-messages.ts',
)
const rustOutput = resolve(
  repositoryRoot,
  'nook-app/nook-platform/nook-app-common/src/generated/i18n_keys.rs',
)
const obsoleteRustOutputs = [
  resolve(
    repositoryRoot,
    'nook-app/nook-platform/nook-core/src/generated/i18n_keys.rs',
  ),
  resolve(
    repositoryRoot,
    'nook-app/nook-platform/nook-auth2/src/generated/i18n_keys.rs',
  ),
]
const landingOutput = resolve(
  repositoryRoot,
  'nook-app/nook-web/nook-web-app/src/landing/generated-message-keys.ts',
)
const browserMessageKeysPath = resolve(
  repositoryRoot,
  'nook-app/nook-web/nook-web-extension/src/lib/browser-message-keys.ts',
)
const checkOnly = process.argv.includes('--check')

/** @typedef {Record<string, string>} CatalogBranch3 */
/** @typedef {Record<string, string | CatalogBranch3>} CatalogBranch2 */
/** @typedef {Record<string, string | CatalogBranch2>} CatalogBranch1 */
/** @typedef {string | CatalogBranch1 | CatalogBranch2 | CatalogBranch3} CatalogNode */
/** @typedef {Record<string, string | CatalogBranch1>} Catalog */
/** @typedef {Catalog | CatalogBranch1 | CatalogBranch2 | CatalogBranch3} CatalogTree */

/**
 * @param {CatalogTree} value
 * @param {string[]} prefix
 * @param {string[]} entries
 */
function flattenCatalog(value, prefix = [], entries = []) {
  for (const [segment, child] of Object.entries(value)) {
    const path = [...prefix, segment]
    if (typeof child === 'string') entries.push(path.join('.'))
    else if (child && typeof child === 'object' && !Array.isArray(child)) {
      flattenCatalog(child, path, entries)
    } else
      throw new Error(
        `translation ${path.join('.')} must be a string or object`,
      )
  }
  return entries
}

/** @param {string} key */
function words(key) {
  return key.split(/[^A-Za-z0-9]+/).filter(Boolean)
}

/** @param {string} key */
function typescriptName(key) {
  return words(key)
    .map((word) => `${word.charAt(0).toUpperCase()}${word.slice(1)}`)
    .join('')
}

/** @param {string} key */
function rustName(key) {
  return words(key)
    .map((word) => word.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toUpperCase())
    .join('_')
}

/** @param {string} value */
function typescriptString(value) {
  return `'${value.replaceAll('\\', '\\\\').replaceAll("'", "\\'")}'`
}

/** @param {string} value */
function camelCase(value) {
  const segments = value.split('_')
  return (
    segments[0] +
    segments
      .slice(1)
      .map((segment) => `${segment.charAt(0).toUpperCase()}${segment.slice(1)}`)
      .join('')
  )
}

/** @param {Catalog} catalog @param {string} key */
function catalogValue(catalog, key) {
  /** @type {Catalog | CatalogNode} */
  let value = catalog
  for (const segment of key.split('.')) {
    if (typeof value === 'string')
      throw new Error(`bootstrap translation ${key} traverses a string`)
    /** @type {[string, CatalogNode] | false} */
    let entry = false
    for (const candidate of Object.entries(value)) {
      if (candidate[0] !== segment) continue
      entry = candidate
      break
    }
    if (!entry) throw new Error(`bootstrap translation ${key} is missing`)
    /** @type {CatalogNode} */
    const nextCatalogValue = entry[1]
    value = nextCatalogValue
  }
  if (typeof value !== 'string') {
    throw new Error(`bootstrap translation ${key} must be a string`)
  }
  return value
}

/** @param {Record<string, Catalog>} catalogs */
function bootstrapMessagesSource(catalogs) {
  const fields = {
    loading: 'onboarding.loading_engine',
    unavailable: 'errors.engine_unavailable',
    migrationCurrentRelease: 'vault_migration.current_release',
    migrationRetiredTitle: 'vault_migration.retired_title',
    migrationRetired: 'vault_migration.retired',
    migrationEarlierTitle: 'vault_migration.earlier_title',
    migrationArchiveUnavailable: 'vault_migration.archive_unavailable',
    migrationTitle: 'vault_migration.title',
    migrationDescription: 'vault_migration.description',
    migrationRetained: 'vault_migration.retained',
    migrationUpgrade: 'vault_migration.upgrade',
    migrationWorking: 'vault_migration.working',
    migrationReleases: 'vault_migration.releases',
    migrationFailed: 'vault_migration.failed',
    migrationProtectDevice: 'vault_migration.protect_device',
    migrationSyncPending: 'vault_migration.sync_pending',
    migrationCheckFailed: 'vault_migration.check_failed',
  }
  return [
    '// @generated by scripts/generate-i18n-keys.mjs; do not edit.',
    '// The Rust-owned locale catalogs are the source of truth.',
    'export const BOOTSTRAP_MESSAGES = {',
    ...Object.entries(catalogs).flatMap(([locale, catalog]) => [
      `  ${locale}: {`,
      ...Object.entries(fields).map(
        ([name, key]) =>
          `    ${name}: ${typescriptString(catalogValue(catalog, key))},`,
      ),
      '  },',
    ]),
    '} as const',
    '',
    'export type BootstrapLocale = keyof typeof BOOTSTRAP_MESSAGES',
    '',
  ].join('\n')
}

/** @param {string[]} keys @param {(key: string) => string} naming @param {string} language */
function validateNames(keys, naming, language) {
  /** @type {Map<string, string>} */
  const owners = new Map()
  for (const key of keys) {
    const name = naming(key)
    const existing = owners.get(name)
    if (existing)
      throw new Error(
        `${language} name collision: ${existing} and ${key} -> ${name}`,
      )
    owners.set(name, key)
  }
}

/** @param {string[]} keys */
function typescriptSource(keys) {
  const importPrefixes = [
    'apple_passwords_import',
    'chrome_passwords_import',
    'dashlane_import',
    'keepassxc_import',
    'keeper_import',
    'lastpass_import',
    'onepassword_import',
    'proton_pass_import',
  ]
  const importSuffixes = [
    'title',
    'description',
    'export_hint_title',
    'export_hint',
    'file_label',
    'supported_types',
    'importing',
    'import',
    'result_imported',
    'result_skipped',
  ]
  /** @type {Record<string, string>} */
  const importGroupNames = {
    apple_passwords_import: 'ApplePasswords',
    chrome_passwords_import: 'ChromePasswords',
    dashlane_import: 'Dashlane',
    keepassxc_import: 'KeePassXc',
    keeper_import: 'Keeper',
    lastpass_import: 'LastPass',
    onepassword_import: 'OnePassword',
    proton_pass_import: 'ProtonPass',
  }
  const importKeyRows = importPrefixes.flatMap((prefix) => [
    `  ${importGroupNames[prefix]}: {`,
    ...importSuffixes.map(
      (suffix) =>
        `    ${camelCase(suffix)}: I18N_KEYS.${typescriptName(`${prefix}.${suffix}`)},`,
    ),
    '  },',
  ])
  return [
    '// @generated by scripts/generate-i18n-keys.mjs; do not edit.',
    '// The Rust-owned locale catalogs are the source of truth.',
    'export const I18N_KEYS = {',
    ...keys.map((key) => `  ${typescriptName(key)}: ${typescriptString(key)},`),
    '} as const',
    '',
    'export type I18nKey = (typeof I18N_KEYS)[keyof typeof I18N_KEYS]',
    'export type PasswordImportMessageKeys = {',
    ...importSuffixes.map((suffix) => `  ${camelCase(suffix)}: I18nKey`),
    '}',
    '',
    'export const PASSWORD_IMPORT_MESSAGE_KEYS = {',
    ...importKeyRows,
    '} as const satisfies Record<string, PasswordImportMessageKeys>',
    '',
  ].join('\n')
}

/** @param {string[]} keys */
function landingTypescriptSource(keys) {
  return [
    '// @generated by scripts/generate-i18n-keys.mjs; do not edit.',
    '// The standalone landing-page catalog is the source of truth.',
    'export const LANDING_MESSAGE_KEYS = {',
    ...keys.map((key) => `  ${typescriptName(key)}: ${typescriptString(key)},`),
    '} as const',
    '',
    'export type LandingMessageKey =',
    '  (typeof LANDING_MESSAGE_KEYS)[keyof typeof LANDING_MESSAGE_KEYS]',
    '',
  ].join('\n')
}

/** @param {string[]} keys */
function rustSource(keys) {
  const declarations = keys.map((key) => {
    const declaration = `pub const ${rustName(key)}: &str = ${JSON.stringify(key)};`
    return declaration.length <= 100
      ? declaration
      : `pub const ${rustName(key)}: &str =\n    ${JSON.stringify(key)};`
  })
  return [
    '// @generated by nook-web-app/scripts/generate-i18n-keys.mjs; do not edit.',
    '// The Rust-owned locale catalogs are the source of truth.',
    ...declarations,
    '',
  ].join('\n')
}

/** @param {string} locale @returns {Promise<Catalog>} */
async function readCatalog(locale) {
  /** @type {unknown} */
  const parsed = JSON.parse(
    await readFile(resolve(localeDirectory, `${locale}.json`), 'utf8'),
  )
  if (!isCatalog(parsed)) {
    throw new Error(`locale ${locale} must contain a catalog object`)
  }
  return parsed
}

/** @param {unknown} value @returns {value is Catalog} */
function isCatalog(value) {
  if (!(value instanceof Object) || Array.isArray(value)) {
    return false
  }
  for (const key of Object.keys(value)) {
    /** @type {unknown} */
    const child = Reflect.get(value, key)
    if (typeof child !== 'string' && !isCatalog(child)) return false
  }
  return true
}

/** @param {string[]} englishKeys @param {string[]} russianKeys */
function compareCatalogKeys(englishKeys, russianKeys) {
  const english = new Set(englishKeys)
  const russian = new Set(russianKeys)
  const missingRussian = englishKeys.filter((key) => !russian.has(key))
  const missingEnglish = russianKeys.filter((key) => !english.has(key))
  if (missingRussian.length || missingEnglish.length) {
    throw new Error(
      `locale key mismatch\nmissing from ru: ${missingRussian.join(', ')}\nmissing from en: ${missingEnglish.join(', ')}`,
    )
  }
}

/** @param {string} path @param {string} expected */
async function verifyOutput(path, expected) {
  let actual = ''
  try {
    actual = await readFile(path, 'utf8')
  } catch {
    // A missing generated file is reported as drift below.
  }
  if (actual !== expected) {
    throw new Error(
      `${relative(repositoryRoot, path)} is stale; run bun run i18n:keys:generate`,
    )
  }
}

const sourceExtensions = new Set([
  '.js',
  '.mjs',
  '.rs',
  '.svelte',
  '.ts',
  '.tsx',
])
const excludedDirectories = new Set([
  '.git',
  '.svelte-kit',
  'coverage',
  'dist',
  'node_modules',
  'nook-wasm-next',
  'target',
])

/** @param {string} directory @param {string[]} files */
async function sourceFiles(directory, files = []) {
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (
      entry.isDirectory() &&
      (excludedDirectories.has(entry.name) ||
        entry.name.startsWith('__compile-contracts-'))
    )
      continue
    const path = resolve(directory, entry.name)
    if (entry.isDirectory()) await sourceFiles(path, files)
    else if (entry.isFile() && sourceExtensions.has(extname(entry.name)))
      files.push(path)
  }
  return files
}

/** @param {string} source */
function literalValues(source) {
  const values = []
  const pattern = /(['"])((?:\\.|(?!\1).)*)\1/g
  for (const match of source.matchAll(pattern)) {
    const value = match[2]
    if (value && !value.includes('\\')) values.push(value)
  }
  return values
}

/** @param {string[]} keys */
async function verifyNoRawCanonicalKeys(keys) {
  const canonical = new Set(keys)
  const allowed = new Set([generatorPath, typescriptOutput, rustOutput])
  const violations = []
  for (const path of await sourceFiles(resolve(repositoryRoot, 'nook-app'))) {
    if (allowed.has(path)) continue
    const source = await readFile(path, 'utf8')
    const rawKeys = [
      ...new Set(literalValues(source).filter((value) => canonical.has(value))),
    ]
    if (rawKeys.length)
      violations.push(
        `${relative(repositoryRoot, path)}: ${rawKeys.join(', ')}`,
      )
  }
  if (violations.length) {
    throw new Error(
      `raw canonical translation keys found:\n${violations.join('\n')}`,
    )
  }
}

async function verifyNoObsoleteRustKeyRegistries() {
  const violations = []
  for (const path of obsoleteRustOutputs) {
    try {
      await readFile(path, 'utf8')
      violations.push(relative(repositoryRoot, path))
    } catch (error) {
      if (
        !(error instanceof Error) ||
        !('code' in error) ||
        error.code !== 'ENOENT'
      )
        throw error
    }
  }
  if (violations.length) {
    throw new Error(
      `obsolete per-crate Rust translation-key registries found:\n${violations.join('\n')}`,
    )
  }
}

async function verifyNoLiteralLookupArguments() {
  const violations = []
  const lookup =
    /(?:\b(?:t|translatedMessage|translatedMessageWithSubstitution|translateFromCatalog|translateWithReplacements|translate_from_catalog|translate_with_replacements)\s*\(|\.t\s*\(|chrome\.i18n\.getMessage\s*\()\s*(["'`])/g
  for (const path of await sourceFiles(resolve(repositoryRoot, 'nook-app'))) {
    if (path === fileURLToPath(import.meta.url)) continue
    const source = await readFile(path, 'utf8')
    for (const match of source.matchAll(lookup)) {
      const line = source.slice(0, match.index).split('\n').length
      violations.push(`${relative(repositoryRoot, path)}:${line}`)
    }
  }
  if (violations.length) {
    throw new Error(
      `literal translation lookup keys found; use a key registry:\n${violations.join('\n')}`,
    )
  }
}

async function verifyNoRawBrowserMessageKeys() {
  const registrySource = await readFile(browserMessageKeysPath, 'utf8')
  const browserKeys = new Set(
    literalValues(registrySource).filter(
      (value) => value.startsWith('widget') || value.startsWith('passkey'),
    ),
  )
  const violations = []
  const extensionSource = resolve(
    repositoryRoot,
    'nook-app/nook-web/nook-web-extension/src',
  )
  for (const path of await sourceFiles(extensionSource)) {
    if (path === browserMessageKeysPath) continue
    const source = await readFile(path, 'utf8')
    const rawKeys = [
      ...new Set(
        literalValues(source).filter((value) => browserKeys.has(value)),
      ),
    ]
    if (rawKeys.length)
      violations.push(
        `${relative(repositoryRoot, path)}: ${rawKeys.join(', ')}`,
      )
  }
  if (violations.length) {
    throw new Error(
      `raw browser translation keys found:\n${violations.join('\n')}`,
    )
  }
}

async function landingKeys() {
  const { landingMessages } = await import('../src/landing/messages.js')
  const englishKeys = Object.keys(landingMessages.en).sort()
  const russianKeys = Object.keys(landingMessages.ru).sort()
  compareCatalogKeys(englishKeys, russianKeys)
  validateNames(englishKeys, typescriptName, 'landing TypeScript')
  return englishKeys
}

const englishCatalog = await readCatalog('en')
const russianCatalog = await readCatalog('ru')
const englishKeys = flattenCatalog(englishCatalog).sort()
const russianKeys = flattenCatalog(russianCatalog).sort()
compareCatalogKeys(englishKeys, russianKeys)
validateNames(englishKeys, typescriptName, 'TypeScript')
validateNames(englishKeys, rustName, 'Rust')

const generatedTypescript = typescriptSource(englishKeys)
const generatedRust = rustSource(englishKeys)
const generatedLandingTypescript = landingTypescriptSource(await landingKeys())
const generatedBootstrapMessages = bootstrapMessagesSource({
  en: englishCatalog,
  ru: russianCatalog,
})
if (checkOnly) {
  await verifyOutput(typescriptOutput, generatedTypescript)
  await verifyOutput(bootstrapMessagesOutput, generatedBootstrapMessages)
  await verifyOutput(rustOutput, generatedRust)
  await verifyOutput(landingOutput, generatedLandingTypescript)
  await verifyNoObsoleteRustKeyRegistries()
  await verifyNoRawCanonicalKeys(englishKeys)
  await verifyNoRawBrowserMessageKeys()
  await verifyNoLiteralLookupArguments()
} else {
  await mkdir(dirname(typescriptOutput), { recursive: true })
  await mkdir(dirname(bootstrapMessagesOutput), { recursive: true })
  await mkdir(dirname(rustOutput), { recursive: true })
  await mkdir(dirname(landingOutput), { recursive: true })
  await writeFile(typescriptOutput, generatedTypescript)
  await writeFile(bootstrapMessagesOutput, generatedBootstrapMessages)
  await writeFile(rustOutput, generatedRust)
  await writeFile(landingOutput, generatedLandingTypescript)
}
