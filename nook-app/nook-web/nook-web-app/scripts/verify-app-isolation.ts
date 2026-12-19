import { existsSync } from 'node:fs'
import { readFile, readdir } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { join, resolve } from 'node:path'
import { brotliCompressSync, constants as zlibConstants } from 'node:zlib'
import { companionWasmReady } from '../../nook-web-shared/src/extension/companion-ready'
import {
  createManifest,
  type CreateExtensionManifestArgs,
  type ExtensionManifestDeployment,
} from '../../nook-web-extension/src/manifest'
import { SIDE_PANEL_PAGE_PATH } from '../../nook-web-extension/src/lib/side-panel-page-path'
import { extensionVaultTargetFromEnvironment } from '../../nook-web-extension/scripts/vault-target'
import {
  sentinel_vault_match_patterns,
  simple_vault_match_pattern,
} from '../../nook-web-shared/src/extension/nook-companion-wasm/nook_companion_wasm.js'
import { VAULT_WORKSPACE_OUTPUT_ALIASES } from '../../nook-web-shared/vite-config'

const webRoot = resolve(import.meta.dir, '../..')
const simpleRoot = join(webRoot, 'nook-vault-simple')
const sentinelRoot = join(webRoot, 'nook-vault-sentinel')
const siteRoot = join(webRoot, 'nook-web-app/dist/site')
const VAULT_WASM_RAW_SIZE_LIMIT = 15_000_000
const VAULT_WASM_BROTLI_SIZE_LIMIT = 8_000_000

async function filesBelow(directory: string): Promise<string[]> {
  const entries = await readdir(directory, { withFileTypes: true })
  const files = await Promise.all(
    entries.map(async (entry) => {
      const path = join(directory, entry.name)
      return entry.isDirectory() ? filesBelow(path) : [path]
    }),
  )
  return files.flat()
}

for (const root of [simpleRoot, sentinelRoot]) {
  if (
    !existsSync(join(root, 'package.json')) ||
    !existsSync(join(root, 'dist/index.html'))
  ) {
    throw new Error(`Independent vault project was not built: ${root}`)
  }
  if (existsSync(join(root, 'dist/migrate.html'))) {
    throw new Error(
      `Vault artifact contains a retired migration route: ${root}`,
    )
  }
  for (const route of VAULT_WORKSPACE_OUTPUT_ALIASES) {
    if (!existsSync(join(root, `dist/${route}.html`))) {
      throw new Error(
        `Vault artifact is missing the ${route} SPA route: ${root}`,
      )
    }
  }
}
if (existsSync(join(siteRoot, 'migration.html'))) {
  throw new Error('Public site artifact contains a retired migration broker.')
}
const siteNotFoundHtml = await readFile(join(siteRoot, '404.html'), 'utf8')
if (
  !siteNotFoundHtml.includes('<h1>404</h1>') ||
  siteNotFoundHtml.includes('Nook — Keys, not accounts')
) {
  throw new Error(
    'Public site artifact must provide a dedicated static not-found page.',
  )
}

const expectedLegacyRoutes = [
  '/site',
  '/site/*',
  '/simple',
  '/simple/*',
  '/sentinel',
  '/sentinel/*',
  '/app',
  '/app/*',
  '/app-logs',
  '/app-logs/*',
  '/app-logs.html',
  '/logs',
  '/logs/*',
  '/logs.html',
  '/extension-connect',
  '/extension-connect/*',
  '/extension-connect.html',
]
const pagesRoutesJson: unknown = JSON.parse(
  await readFile(join(siteRoot, '_routes.json'), 'utf8'),
)
const pagesRoutes = decodePagesRoutes(pagesRoutesJson)
if (
  pagesRoutes.version !== 1 ||
  JSON.stringify(pagesRoutes.include) !==
    JSON.stringify(expectedLegacyRoutes) ||
  JSON.stringify(pagesRoutes.exclude) !== '[]'
) {
  throw new Error(
    'Public site artifact must invoke its Pages Function only for retired app routes.',
  )
}

type PagesWorker = {
  fetch(
    request: Request,
    env: { ASSETS: { fetch(request: Request): Promise<Response> } },
  ): Promise<Response>
}
type PagesWorkerEnvironment = {
  ASSETS: { fetch(request: Request): Promise<Response> }
}
type PagesRoutes = {
  version?: number
  include?: string[]
  exclude?: string[]
}

function decodePagesRoutes(value: unknown): PagesRoutes {
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    throw new Error(
      'Public site artifact must invoke its Pages Function only for retired app routes.',
    )
  }
  const routes: PagesRoutes = {}
  if ('version' in value) {
    if (typeof value.version !== 'number') {
      throw new TypeError('Pages routes version must be a number.')
    }
    routes.version = value.version
  }
  if ('include' in value) routes.include = decodeRouteList(value.include)
  if ('exclude' in value) routes.exclude = decodeRouteList(value.exclude)
  return routes
}

function decodeRouteList(value: unknown): string[] {
  if (!Array.isArray(value)) {
    throw new TypeError('Pages routes entry must be an array.')
  }
  const routes: string[] = []
  for (const route of value) {
    if (typeof route !== 'string') {
      throw new TypeError('Pages routes include a non-string value.')
    }
    routes.push(route)
  }
  return routes
}

const requireFromApp = createRequire(import.meta.url)

function decodePagesWorker(value: unknown): PagesWorker {
  if (
    !value ||
    typeof value !== 'object' ||
    Array.isArray(value) ||
    !('default' in value) ||
    !value.default ||
    typeof value.default !== 'object' ||
    Array.isArray(value.default) ||
    !('fetch' in value.default) ||
    typeof value.default.fetch !== 'function'
  ) {
    throw new Error(
      'Public site Pages Function has an invalid worker contract.',
    )
  }
  const worker = value.default
  const fetchHandler = value.default.fetch
  return {
    async fetch(
      request: Request,
      env: PagesWorkerEnvironment,
    ): Promise<Response> {
      const response: unknown = await fetchHandler.call(worker, request, env)
      if (!(response instanceof Response)) {
        throw new TypeError('Pages Function did not return a Response.')
      }
      return response
    },
  }
}

const pagesWorkerModule: unknown = requireFromApp(join(siteRoot, '_worker.js'))
const pagesWorker = decodePagesWorker(pagesWorkerModule)
class StaticAssetRequestCensus {
  private count = 0

  record(): void {
    this.count += 1
  }

  current(): number {
    return this.count
  }
}

const staticAssetRequests = new StaticAssetRequestCensus()
const workerEnv: PagesWorkerEnvironment = {
  ASSETS: {
    async fetch(): Promise<Response> {
      staticAssetRequests.record()
      return new Response('asset')
    },
  },
}
for (const path of [
  '/site',
  '/site/deep/link',
  '/simple/',
  '/sentinel/deep/link',
  '/app/',
  '/app/deep/link',
  '/app-logs',
  '/app-logs.html',
  '/logs/deep/link',
  '/logs.html',
  '/extension-connect',
  '/extension-connect.html',
]) {
  const response = await pagesWorker.fetch(
    new Request(`https://dev.nokey.sh${path}`),
    workerEnv,
  )
  if (
    response.status !== 404 ||
    response.headers.get('Cache-Control') !== 'no-store'
  ) {
    throw new Error(`Pages Function must return an uncached 404 for ${path}.`)
  }
}
if (staticAssetRequests.current() !== 0) {
  throw new Error('Retired app routes must not reach Pages static assets.')
}
for (const path of ['/', '/sitemap.xml']) {
  const response = await pagesWorker.fetch(
    new Request(`https://dev.nokey.sh${path}`),
    workerEnv,
  )
  if (response.status !== 200) {
    throw new Error(`Pages Function must delegate ${path} to static assets.`)
  }
}
if (staticAssetRequests.current() !== 2) {
  throw new Error('Public landing routes must remain static asset requests.')
}

const simpleHtml = await readFile(join(simpleRoot, 'dist/index.html'), 'utf8')
const sentinelHtml = await readFile(
  join(sentinelRoot, 'dist/index.html'),
  'utf8',
)
if (!simpleHtml.includes('name="nook-app-kind" content="simple"')) {
  throw new Error('Simple Vault artifact is missing its fixed app identity.')
}
if (!sentinelHtml.includes('name="nook-app-kind" content="sentinel"')) {
  throw new Error('Sentinel Vault artifact is missing its fixed app identity.')
}
for (const [appName, html] of [
  ['Simple', simpleHtml],
  ['Sentinel', sentinelHtml],
] as const) {
  if (
    !html.includes('rel="preload"') ||
    !html.includes('as="fetch"') ||
    !html.includes('type="application/wasm"')
  ) {
    throw new Error(`${appName} Vault must preload its engine WASM asset.`)
  }
}
for (const artifact of [
  join(simpleRoot, 'dist'),
  join(webRoot, 'nook-web-app/dist'),
  join(webRoot, 'nook-web-app/dist/simple'),
]) {
  if (!existsSync(join(artifact, 'join.html'))) {
    throw new Error(`Missing private Drive join route in ${artifact}`)
  }
}
if (existsSync(join(sentinelRoot, 'dist/join.html'))) {
  throw new Error(
    'Sentinel Vault artifact contains a private Drive join route.',
  )
}
if (!existsSync(join(simpleRoot, 'dist/extension-connect.html'))) {
  throw new Error(
    'Simple Vault artifact is missing its extension consent route.',
  )
}
if (existsSync(join(sentinelRoot, 'dist/extension-connect.html'))) {
  throw new Error(
    'Sentinel Vault artifact contains an extension consent route.',
  )
}
for (const appKind of ['simple', 'sentinel'] as const) {
  const previewHtml = await readFile(
    join(webRoot, `nook-web-app/dist/${appKind}/index.html`),
    'utf8',
  )
  if (!previewHtml.includes(`name="nook-app-kind" content="${appKind}"`)) {
    throw new Error(
      `PR preview is missing the independent ${appKind} artifact.`,
    )
  }
}
for (const root of [simpleRoot, sentinelRoot]) {
  const headers = await readFile(join(root, 'dist/_headers'), 'utf8')
  for (const required of [
    'Content-Security-Policy:',
    "frame-ancestors 'none'",
    'https://accounts.google.com/gsi/client',
    'https://cdn.apple-cloudkit.com',
    'X-Content-Type-Options: nosniff',
  ]) {
    if (!headers.includes(required)) {
      throw new Error(
        `${root} is missing required security header: ${required}`,
      )
    }
  }
}

const sharedBindings = await readFile(
  join(webRoot, 'nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js'),
  'utf8',
)
for (const requiredExport of [
  'configure_vault_application',
  'configured_vault_application',
  'add_keyring_member',
]) {
  if (!sharedBindings.includes(requiredExport)) {
    throw new Error(`Shared WASM is missing ${requiredExport}.`)
  }
}
for (const retiredExport of [
  'beginVaultMigration',
  'buildVaultMigrationCapsule',
  'acceptVaultMigrationCapsule',
  'finishVaultMigrationWithPasskey',
  'validateVaultMigrationRequestOrigin',
]) {
  if (sharedBindings.includes(retiredExport)) {
    throw new Error(`Shared WASM still exports ${retiredExport}.`)
  }
}

const sentinelText = (
  await Promise.all(
    (await filesBelow(join(sentinelRoot, 'dist')))
      .filter((path) => path.endsWith('.js') || path.endsWith('.html'))
      .map((path) => readFile(path, 'utf8')),
  )
).join('\n')
for (const forbidden of [
  'nook:extension-pairing-approved',
  'sync-provider-credentials',
  'configureVaultExtensionConnectScopeRuntime',
  'extension_vault_access_scope',
  'is_extension_connect_scope',
]) {
  if (sentinelText.includes(forbidden)) {
    throw new Error(
      `Sentinel Vault bundle contains extension protocol token: ${forbidden}`,
    )
  }
}

const vaultArtifacts = await Promise.all(
  [simpleRoot, sentinelRoot].map(async (root) => {
    const files = await filesBelow(join(root, 'dist'))
    // Feature WASM (the zxing QR reader) ships beside the vault engine; select
    // the engine by the same name the HTML preload uses.
    const wasmFiles = files.filter(
      (path) => path.includes('nook_wasm_bg') && path.endsWith('.wasm'),
    )
    if (wasmFiles.length !== 1) {
      throw new Error(
        `${root} must contain exactly one vault WASM asset, found ${wasmFiles.length}.`,
      )
    }
    if (files.some((path) => path.includes('nook_companion_wasm'))) {
      throw new Error(`${root} eagerly ships the companion WASM package.`)
    }
    const [wasmFile] = wasmFiles
    if (!wasmFile) throw new Error(`${root} has no vault WASM asset.`)
    return readFile(wasmFile)
  }),
)
const [simpleVaultArtifact, sentinelVaultArtifact] = vaultArtifacts
if (!simpleVaultArtifact || !sentinelVaultArtifact) {
  throw new Error('Both vault artifacts are required for isolation checks.')
}
if (!simpleVaultArtifact.equals(sentinelVaultArtifact)) {
  throw new Error('Simple and Sentinel must ship the same audited vault WASM.')
}
const vaultWasm = simpleVaultArtifact
const brotliOptions: Parameters<typeof brotliCompressSync>[1] = {
  params: {
    [zlibConstants.BROTLI_PARAM_QUALITY]: 11,
  },
}
const brotliSize = brotliCompressSync(vaultWasm, brotliOptions).byteLength
const wasmBuildMode = await readFile(
  join(
    webRoot,
    'nook-web-shared/src/vault-app/lib/nook-wasm/nook-wasm-build-mode',
  ),
  'utf8',
)
const normalizedWasmBuildMode = wasmBuildMode.trim()
if (
  normalizedWasmBuildMode !== 'no-opt' &&
  normalizedWasmBuildMode !== 'optimized'
) {
  throw new Error(
    `Unsupported vault WASM build mode: ${normalizedWasmBuildMode}`,
  )
}
if (normalizedWasmBuildMode === 'optimized') {
  if (
    vaultWasm.byteLength > VAULT_WASM_RAW_SIZE_LIMIT ||
    brotliSize > VAULT_WASM_BROTLI_SIZE_LIMIT
  ) {
    throw new Error(
      `Optimized vault WASM exceeds its size budget: raw=${vaultWasm.byteLength}/${VAULT_WASM_RAW_SIZE_LIMIT}, brotli=${brotliSize}/${VAULT_WASM_BROTLI_SIZE_LIMIT}.`,
    )
  }
}

// createManifest reads companion WASM defaults; await init before calling it.
await companionWasmReady
// Verify the manifest of the one Simple vault this build pairs with:
// NOOK_EXTENSION_VAULT, or the default target when it is absent.
const { simpleVaultBaseUrl: targetSimpleVaultBaseUrl } =
  extensionVaultTargetFromEnvironment()
const targetSimpleVaultMatch = simple_vault_match_pattern(
  targetSimpleVaultBaseUrl,
)
const productionManifestDeployment: ExtensionManifestDeployment = {
  key: 'production-key',
  name: 'Nook Passwords',
  shortName: 'Nook',
  versionName: '1.0.0 (production)',
}
const productionManifestArgs: CreateExtensionManifestArgs = {
  version: '1.0.0',
  simpleVaultBaseUrl: targetSimpleVaultBaseUrl,
  deployment: productionManifestDeployment,
}
const manifest = createManifest(productionManifestArgs)
if (
  manifest.externally_connectable.matches.length !== 1 ||
  manifest.externally_connectable.matches[0] !== targetSimpleVaultMatch
) {
  throw new Error(
    `Extension external connections are not only ${targetSimpleVaultMatch}.`,
  )
}
const broadScripts = manifest.content_scripts.filter((script) =>
  script.matches.includes('<all_urls>'),
)
if (
  !manifest.content_scripts.every(
    (script) =>
      script.matches.includes('<all_urls>') ||
      (script.matches.length === 1 &&
        script.matches[0] === targetSimpleVaultMatch),
  )
) {
  throw new Error(
    `Extension content scripts target an origin other than ${targetSimpleVaultMatch}.`,
  )
}
for (const sentinelExclusion of [
  'https://sentinel.nokey.sh/*',
  ...sentinel_vault_match_patterns(targetSimpleVaultBaseUrl),
]) {
  if (
    !manifest.content_scripts.every((script) =>
      script.exclude_matches.includes(sentinelExclusion),
    )
  ) {
    throw new Error(
      `Extension content scripts do not exclude Sentinel Vault (${sentinelExclusion}).`,
    )
  }
}
for (const requiredExclusion of [
  'https://simple.nokey.sh/*',
  'https://simple.meta-secret.io/*',
  'https://sentinel.nokey.sh/*',
  'https://simple.dev.nokey.sh/*',
  'https://sentinel.dev.nokey.sh/*',
  'https://*.nokey-simple.pages.dev/*',
  'https://*.nokey-sentinel.pages.dev/*',
]) {
  if (
    !broadScripts.every((script) =>
      script.exclude_matches.includes(requiredExclusion),
    )
  ) {
    throw new Error(
      `Extension autofill scripts do not exclude every vault channel (${requiredExclusion}).`,
    )
  }
}
const contentScript = await readFile(
  join(webRoot, 'nook-web-extension/src/content/autofill.ts'),
  'utf8',
)
if (!contentScript.includes('isRuntimeNookVaultAppUrl(location.href)')) {
  throw new Error(
    'Extension content script lacks a channel-agnostic Nook vault runtime guard.',
  )
}

const previewManifestDeployment: ExtensionManifestDeployment = {
  key: 'preview-key',
  name: 'Nook Passwords Preview',
  shortName: 'Nook Preview',
  versionName: '1.0.0 (preview)',
}
const previewManifestArgs: CreateExtensionManifestArgs = {
  version: '1.0.0',
  simpleVaultBaseUrl: 'https://pr-391.nokey-simple.pages.dev/',
  deployment: previewManifestDeployment,
}
const previewManifest = createManifest(previewManifestArgs)
if (
  // The toolbar button opens the extension's side panel; it has no popup.
  previewManifest.side_panel.default_path !== SIDE_PANEL_PAGE_PATH ||
  'default_popup' in previewManifest.action ||
  previewManifest.background.service_worker !==
    'background/service-worker.js' ||
  previewManifest.externally_connectable.matches[0] !==
    'https://pr-391.nokey-simple.pages.dev/*' ||
  !previewManifest.content_scripts[0]?.exclude_matches.includes(
    'https://pr-391.nokey-sentinel.pages.dev/*',
  )
) {
  throw new Error('Extension preview target is not path-isolated by app.')
}

console.log(
  `Verified independent Simple and Sentinel artifacts, extension isolation, and vault WASM size raw=${vaultWasm.byteLength} brotli=${brotliSize}.`,
)
