import releaseRoutes from '../nook-web-shared/config/generated-release-routes.json' with { type: 'json' }
import { defineConfig, type Plugin } from 'vitest/config'
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { localWasmReload } from './local-wasm-reload'
import { localDevelopmentReaders } from './local-development-readers'
import { installNativePreviewAssets } from '../nook-web-shared/native-preview-assets.ts'
import { fileURLToPath } from 'node:url'
import { loadEnv, type PreviewServer, type ViteDevServer } from 'vite'
import tailwindcss from '@tailwindcss/vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { svelteTesting } from '@testing-library/svelte/vite'
import {
  RobotsDocument,
  SitemapDocument,
  ConfiguredSiteUrlEnvironment,
  DefaultSiteUrlEnvironment,
  SiteUrlConfiguration,
  type SiteUrlEnvironment,
} from '../nook-web-shared/src/vault-app/lib/content/sitemap.ts'
import {
  VAULT_WORKSPACE_OUTPUT_ALIASES,
  VAULT_WORKSPACE_SPA_PATHS,
  privateOpenPgp,
  writeShellAlias,
  type ShellAliasWrite,
} from '../nook-web-shared/vite-config.ts'

/** Entry pages and env files resolve from this config's directory, so the dev
 * server finds them whichever directory Vite starts in. */
const appRoot = dirname(fileURLToPath(import.meta.url))
const runsOnBun = 'Bun' in globalThis
const viteBase = runsOnBun ? Bun.env.VITE_BASE : process.env.VITE_BASE
/** Vite serves HTTPS over HTTP/2, whose Bun server never emits the WebSocket
 * upgrade, so on Bun HMR gets its own HTTP/1.1 TLS port. */
const BUN_HTTPS_HMR_PORT = 24678
const simpleAppUrl =
  process.env.VITE_SIMPLE_APP_URL?.trim() || 'https://simple.nokey.sh'
const sentinelAppUrl =
  process.env.VITE_SENTINEL_APP_URL?.trim() || 'https://sentinel.nokey.sh'

const COMMON_APP_SPA_PATHS = new Set([
  ...VAULT_WORKSPACE_SPA_PATHS,
  '/app-logs',
  '/logs',
  '/privacy',
  '/terms',
])
const NOT_FOUND_PATHS = new Set(['/schema.xml'])
const APP_SHELL_ALIASES = [
  ...VAULT_WORKSPACE_OUTPUT_ALIASES,
  'app-logs',
  'extension-connect',
  'join',
  'logs',
]
const STATIC_NOT_FOUND_DOCUMENT = `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <meta name="robots" content="noindex" />
    <title>404</title>
  </head>
  <body>
    <main><h1>404</h1></main>
  </body>
</html>
`

/** Point landing calls-to-action at the vault apps in the same deployment channel. */
function deploymentChannelLinks(): Plugin {
  return {
    name: 'deployment-channel-links',
    transformIndexHtml(html) {
      return html
        .replaceAll('https://simple.nokey.sh', simpleAppUrl)
        .replaceAll('https://sentinel.nokey.sh', sentinelAppUrl)
    },
  }
}

function requiredEnvironmentPath(
  env: Record<string, string>,
  name: string,
): string {
  const value = env[name]?.trim()
  if (!value) {
    throw new Error(`${name} is required when local HTTPS is enabled`)
  }
  return value
}

function routeSpaRequestsToApp(
  server: ViteDevServer | PreviewServer,
  appKind: string,
  serveReleaseChooser: boolean,
): void {
  server.middlewares.use((request, response, next) => {
    const requestUrl = request.url
    if (!requestUrl) {
      next()
      return
    }

    const suffixIndex = requestUrl.search(/[?#]/)
    const pathname =
      suffixIndex === -1 ? requestUrl : requestUrl.slice(0, suffixIndex)
    const suffix = suffixIndex === -1 ? '' : requestUrl.slice(suffixIndex)
    const normalizedPath = pathname.replace(/\/$/, '') || '/'

    if (
      NOT_FOUND_PATHS.has(normalizedPath) ||
      normalizedPath === '/site/schema.xml'
    ) {
      response.statusCode = 404
      response.setHeader('Content-Type', 'text/plain; charset=utf-8')
      response.end('Not Found')
      return
    }

    const appSpaPaths =
      appKind === 'unified-development'
        ? new Set([...COMMON_APP_SPA_PATHS, '/extension-connect', '/join'])
        : new Set<string>()
    const devReleaseChooser =
      appKind === 'unified-development' &&
      serveReleaseChooser &&
      releaseRoutes.some(({ paths }) => paths.includes(normalizedPath))
    if (appSpaPaths.has(normalizedPath) || devReleaseChooser) {
      request.url = `/app/index.html${suffix}`
    }
    next()
  })
}

/** Keep the public landing alias and route SPA fallbacks into the vault app. */
function spaFallback(appKind: string, outputDirectory: string): Plugin {
  return {
    name: 'spa-fallback',
    configureServer(server) {
      routeSpaRequestsToApp(server, appKind, true)
    },
    configurePreviewServer(server) {
      routeSpaRequestsToApp(server, appKind, false)
      installNativePreviewAssets(server)
    },
    writeBundle() {
      const outDir = join(process.cwd(), outputDirectory)
      if (appKind === 'site') {
        copyFileSync(join(outDir, 'index.html'), join(outDir, 'about.html'))
        writeFileSync(join(outDir, '404.html'), STATIC_NOT_FOUND_DOCUMENT)
        copyFileSync(
          join(process.cwd(), 'cloudflare-pages/legacy-route-worker.js'),
          join(outDir, '_worker.js'),
        )
        copyFileSync(
          join(process.cwd(), 'cloudflare-pages/_routes.json'),
          join(outDir, '_routes.json'),
        )
        return
      }
      const appShell = join(outDir, 'app/index.html')
      copyFileSync(appShell, join(outDir, 'index.html'))
      copyFileSync(appShell, join(outDir, '404.html'))
      for (const alias of APP_SHELL_ALIASES) {
        if (
          alias !== 'extension-connect' ||
          appKind === 'unified-development'
        ) {
          const aliasWrite: ShellAliasWrite = { shell: appShell, outDir, alias }
          writeShellAlias(aliasWrite)
        }
      }
    },
  }
}

/** Emit sitemap.xml and robots.txt for production deploys (nokey.sh). */
const SeoStaticFileKind = {
  Served: 'served',
  PassThrough: 'pass-through',
} as const

function currentSiteUrlEnvironment(): SiteUrlEnvironment {
  const configuredSiteUrl = process.env.VITE_SITE_URL
  return typeof configuredSiteUrl === 'string'
    ? new ConfiguredSiteUrlEnvironment(configuredSiteUrl)
    : new DefaultSiteUrlEnvironment()
}

function seoStaticFiles(outputDirectory: string): Plugin {
  const serveDevelopmentSeoFiles = (server: ViteDevServer): void => {
    server.middlewares.use((request, response, next) => {
      const pathname = request.url?.split(/[?#]/, 1)[0]
      const siteUrl = new SiteUrlConfiguration(currentSiteUrlEnvironment()).url
      const sitemapArgs: ConstructorParameters<typeof SitemapDocument>[0] = {
        siteUrl,
        lastmod: new Date(),
      }
      const staticFile =
        pathname === '/robots.txt'
          ? {
              kind: SeoStaticFileKind.Served,
              body: new RobotsDocument(siteUrl).text,
              contentType: 'text/plain; charset=utf-8',
            }
          : pathname === '/sitemap.xml'
            ? {
                kind: SeoStaticFileKind.Served,
                body: new SitemapDocument(sitemapArgs).xml,
                contentType: 'application/xml; charset=utf-8',
              }
            : { kind: SeoStaticFileKind.PassThrough }
      if (staticFile.kind === SeoStaticFileKind.PassThrough) {
        next()
        return
      }

      response.statusCode = 200
      response.setHeader('Content-Type', staticFile.contentType)
      response.end(staticFile.body)
    })
  }

  return {
    name: 'seo-static-files',
    configureServer(server) {
      serveDevelopmentSeoFiles(server)
    },
    writeBundle() {
      const outDir = join(process.cwd(), outputDirectory)
      const siteUrl = new SiteUrlConfiguration(currentSiteUrlEnvironment()).url
      const sitemapArgs: ConstructorParameters<typeof SitemapDocument>[0] = {
        siteUrl,
        lastmod: new Date(),
      }
      writeFileSync(
        join(outDir, 'sitemap.xml'),
        new SitemapDocument(sitemapArgs).xml,
      )
      writeFileSync(
        join(outDir, 'robots.txt'),
        new RobotsDocument(siteUrl).text,
      )
    },
  }
}

// https://vite.dev/config/
export default defineConfig(({ mode, command }) => {
  const env = loadEnv(mode, appRoot, '')
  const releasePublic = command === 'serve' && env.NOOK_DEV_RELEASE_PUBLIC
  const localHttps = env.NOOK_LOCAL_HTTPS === '1'
  const appKind =
    env.VITE_NOOK_APP_KIND === 'site' ? 'site' : 'unified-development'
  const [outputDirectory = 'dist'] = [env.VITE_NOOK_OUT_DIR]
  const input: Record<string, string> =
    appKind === 'site'
      ? {
          landing: join(appRoot, 'index.html'),
        }
      : {
          landing: join(appRoot, 'index.html'),
          app: join(appRoot, 'app/index.html'),
        }

  return {
    // The standalone landing is deployed at the public root and mounted under
    // /site/ in assembled previews. Relative assets keep both artifacts
    // self-contained instead of coupling the site bundle to either mount path.
    base: appKind === 'site' ? './' : ((...[v = '/']) => v)(viteBase),
    ...(releasePublic ? { publicDir: releasePublic } : {}),
    plugins: [
      ...(releasePublic
        ? [localDevelopmentReaders(releasePublic), localWasmReload()]
        : []),
      privateOpenPgp,
      tailwindcss(),
      svelte(),
      svelteTesting(),
      deploymentChannelLinks(),
      spaFallback(appKind, outputDirectory),
      seoStaticFiles(outputDirectory),
    ],
    build: {
      outDir: outputDirectory,
      emptyOutDir: true,
      rollupOptions: {
        input,
      },
    },
    resolve: {
      alias: {
        $lib: new URL('../nook-web-shared/src/vault-app/lib', import.meta.url)
          .pathname,
        '$vault-shared': new URL(
          '../nook-web-shared/src/vault-app',
          import.meta.url,
        ).pathname,
        '$web-shared': new URL('../nook-web-shared/src', import.meta.url)
          .pathname,
        '$app-wasm': new URL(
          '../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm',
          import.meta.url,
        ).pathname,
      },
    },
    server: {
      ...(localHttps
        ? {
            https: {
              cert: readFileSync(
                requiredEnvironmentPath(env, 'NOOK_LOCAL_HTTPS_CERT_PATH'),
              ),
              key: readFileSync(
                requiredEnvironmentPath(env, 'NOOK_LOCAL_HTTPS_KEY_PATH'),
              ),
            },
            ...(runsOnBun ? { ws: { port: BUN_HTTPS_HMR_PORT } } : {}),
          }
        : {}),
      fs: {
        allow: ['../../..'],
      },
    },
    test: {
      alias: {
        'nook-wasm': new URL(
          '../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js',
          import.meta.url,
        ).pathname,
      },
      include: ['tests/unit/**/*.{test,spec}.{js,ts}'],
      exclude: ['e2e/**', 'node_modules/**'],
      environment: 'happy-dom',
      // happy-dom 21 loads no iframe page unless asked; the foreign document
      // realm tests build theirs from an iframe.
      environmentOptions: {
        happyDOM: { settings: { enableIframePageLoading: true } },
      },
      setupFiles: ['tests/unit/setup-wasm.ts'],
      isolate: true,
      pool: 'forks',
      fileParallelism: true,
      // Vitest resolves available parallelism; VITEST_MAX_WORKERS overrides it.
      maxWorkers: '100%',
    },
  }
})
