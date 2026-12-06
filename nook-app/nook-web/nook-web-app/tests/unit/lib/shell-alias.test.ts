import { describe, expect, test } from 'vitest'
import { ApplicationPath } from '$lib/runtime/routes'
import { WorkspaceLocation, WorkspaceRoute } from '$lib/app/workspace-route'
import { shellForAlias } from '../../../../nook-web-shared/shell-alias'
import { VAULT_WORKSPACE_SPA_PATHS } from '../../../../nook-web-shared/vault-workspace-paths'

const shell =
  '<link rel="icon" href="./favicon.png" /><script type="module" src="./assets/index.js"></script>'

describe('route shell aliases', () => {
  test('keeps a top-level alias pointing at its sibling assets', () => {
    expect(shellForAlias(shell, 'vault')).toBe(shell)
  })

  test('points a nested alias back at the app root', () => {
    expect(shellForAlias(shell, 'identity/devices')).toBe(
      '<link rel="icon" href="../favicon.png" /><script type="module" src="../assets/index.js"></script>',
    )
  })

  test.each([
    'v3.2.0-rc--1',
    'v3.2.0+linux--arm',
    'v3.1.0-rc--01.-',
    'v3.1.0--',
  ])(
    'keeps the chooser, its assets, and return navigation within pinned %s',
    (tag) => {
      const mount = '/releases/' + tag
      const initial = new ApplicationPath(mount + '/identity/keys')
      const chooser = new ApplicationPath(initial.link('/releases/ru'))
      expect(chooser.relative).toBe('/releases/ru')
      expect(chooser.releaseMount).toBe(mount)
      expect(chooser.link('/')).toBe(mount + '/')
      expect(
        new URL(
          '../assets/main.js',
          'https://simple.nokey.sh' + chooser.link('/releases/ru'),
        ).pathname,
      ).toBe(mount + '/assets/main.js')
    },
  )
  test.each([
    'v03.2.0',
    'v3.2.0-01',
    'v3.2.0-rc..1',
    'v2.9.0',
    'v18446744073709551616.0.0',
    'v3.2.0%2fadmin',
  ])('rejects %s as a pinned release mount', (tag) =>
    expect(
      new ApplicationPath('/releases/' + tag + '/releases/').releaseMount,
    ).toBe(''),
  )
  test('a reloaded deep link loads every shell asset from the same release', () => {
    const release = 'https://simple.nokey.sh/releases/v3.0.1/'
    const alias = 'identity/devices/add'
    const shellWithWasm =
      shell + '<link rel="preload" href="./assets/nook.wasm" />'
    const page = new DOMParser().parseFromString(
      shellForAlias(shellWithWasm, alias),
      'text/html',
    )
    const requested = [...page.querySelectorAll('script, link')].map((tag) =>
      new URL(
        tag.getAttribute('src') || tag.getAttribute('href') || '',
        release + alias,
      ).toString(),
    )
    expect(requested).toEqual([
      release + 'favicon.png',
      release + 'assets/index.js',
      release + 'assets/nook.wasm',
    ])
  })

  test('leaves an absolute-base shell unchanged', () => {
    const absolute =
      '<script type="module" src="/app/assets/index.js"></script>'
    expect(shellForAlias(absolute, 'identity/devices')).toBe(absolute)
  })

  test('serves the app shell at every workspace page, so a reload stays in the app', () => {
    for (const route of Object.values(WorkspaceRoute)) {
      expect(VAULT_WORKSPACE_SPA_PATHS).toContain(
        new WorkspaceLocation(route).path,
      )
    }
  })
})
