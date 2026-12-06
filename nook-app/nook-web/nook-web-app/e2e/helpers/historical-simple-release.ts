import { execFileSync } from 'node:child_process'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { test } from '@playwright/test'

/** Mount the published baseline on its original same-origin path using native WebAuthn. */
export const baselineTest = test.extend({
  page: async ({ page }, use) => {
    const artifact = fileURLToPath(
      new URL(
        '../../../../../infra/release-history/v3.0.1/simple-site.tar.gz',
        import.meta.url,
      ),
    )
    const directory = await mkdtemp(join(tmpdir(), 'nook-v3.0.1-'))
    try {
      execFileSync('tar', ['-xzf', artifact, '-C', directory])
      await page.route('**/simple/**', (route) => {
        const pathname = new URL(route.request().url()).pathname
        const resource = pathname.slice('/simple/'.length) || 'index.html'
        const path = join(
          directory,
          extname(resource) ? resource : resource + '.html',
        )
        return route.fulfill({ path })
      })
      await use(page)
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
})

/** Use the deployment generator and the archived Simple artifact together. */
export const catalogTest = baselineTest.extend({
  page: async ({ page }, use) => {
    const repository = fileURLToPath(
      new URL('../../../../../', import.meta.url),
    )
    const directory = await mkdtemp(join(tmpdir(), 'nook-release-list-'))
    try {
      execFileSync(
        'bun',
        ['.github/scripts/ci-main-release-catalog.ts', directory],
        {
          cwd: repository,
        },
      )
      await page.route(/\/releases\/(?:index\.json|ru\.html)?$/, (route) => {
        const path = new URL(route.request().url()).pathname
        const file =
          path === '/releases/' ? 'index.html' : path.slice('/releases/'.length)
        return route.fulfill({ path: join(directory, file) })
      })
      await use(page)
    } finally {
      await rm(directory, { recursive: true, force: true })
    }
  },
})
