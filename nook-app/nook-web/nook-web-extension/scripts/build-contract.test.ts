import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import { createContext, runInContext } from 'node:vm'

import { expect, test } from 'bun:test'
import {
  ExtensionDiagnosticBuildAvailability,
  ExtensionDiagnosticBuildPolicy,
  ExtensionEntrypointBuildFormat,
  ExtensionPageBuild,
  ExtensionPageBuildPlan,
  ExtensionPageOutput,
  extensionEntrypointBuildPolicy,
} from './build-contract'
import { SIDE_PANEL_PAGE_PATH } from '../src/lib/side-panel-page-path'

test('uses classic IIFE output for content scripts and module output elsewhere', () => {
  expect(
    extensionEntrypointBuildPolicy.format({
      entrypoint: 'src/content/autofill.ts',
    }),
  ).toBe(ExtensionEntrypointBuildFormat.Classic)
  expect(
    extensionEntrypointBuildPolicy.format({
      entrypoint: 'src/content/webauthn-content.ts',
    }),
  ).toBe(ExtensionEntrypointBuildFormat.Classic)
  expect(
    extensionEntrypointBuildPolicy.format({
      entrypoint: 'src/background/service-worker.ts',
    }),
  ).toBe(ExtensionEntrypointBuildFormat.Module)
})

test('keeps the detector trace off unless a non-production build asks', () => {
  const policy = new ExtensionDiagnosticBuildPolicy()
  for (const channel of ['development', 'local', 'pr-408']) {
    expect(policy.availability({ channel, requested: '' })).toBe(
      ExtensionDiagnosticBuildAvailability.Disabled,
    )
    expect(policy.availability({ channel, requested: 'enabled' })).toBe(
      ExtensionDiagnosticBuildAvailability.Enabled,
    )
  }
  expect(
    policy.availability({ channel: 'production', requested: 'enabled' }),
  ).toBe(ExtensionDiagnosticBuildAvailability.Disabled)
})

test('emits an executable self-contained classic autofill bundle', async () => {
  const fixtureRoot = await mkdtemp(resolve(tmpdir(), 'nook-autofill-bundle-'))
  try {
    const dependency = resolve(fixtureRoot, 'dependency.ts')
    const entrypoint = resolve(fixtureRoot, 'entry.ts')
    await writeFile(dependency, 'export const ready = true', 'utf8')
    await writeFile(
      entrypoint,
      "import { ready } from './dependency'; export const state = ready;",
      'utf8',
    )
    const built = await Bun.build({
      entrypoints: [entrypoint],
      target: 'browser',
      format: extensionEntrypointBuildPolicy.format({
        entrypoint: 'src/content/autofill.ts',
      }),
      minify: false,
      splitting: false,
    })
    expect(built.success).toBe(true)
    const [output] = built.outputs
    if (!output) throw new Error('Classic autofill bundle was not emitted.')
    const source = await output.text()
    expect(source).not.toMatch(/^\s*(import|export)\b/m)
    expect(source).not.toContain('import.meta')
    expect(source).not.toMatch(/^\s*await\b/m)
    runInContext(source, createContext({}))
  } finally {
    await rm(fixtureRoot, { recursive: true, force: true })
  }
})

test('rejects top-level await when compiling the classic autofill format', async () => {
  const fixtureRoot = await mkdtemp(resolve(tmpdir(), 'nook-autofill-tla-'))
  try {
    const entrypoint = resolve(fixtureRoot, 'entry.ts')
    await writeFile(entrypoint, 'await Promise.resolve()', 'utf8')
    expect(() =>
      Bun.build({
        entrypoints: [entrypoint],
        target: 'browser',
        format: extensionEntrypointBuildPolicy.format({
          entrypoint: 'src/content/autofill.ts',
        }),
        minify: false,
        splitting: false,
      }),
    ).toThrow()
  } finally {
    await rm(fixtureRoot, { recursive: true, force: true })
  }
})

test('builds the side panel with the Nook tab and no toolbar popup page', () => {
  const plan = new ExtensionPageBuildPlan()
  const pages = plan.layout(ExtensionPageBuild.Pages)
  // One build for both pages keeps one copy of each WASM binary.
  expect(pages).toEqual({
    root: 'src',
    outDir: '',
    output: ExtensionPageOutput.Shared,
    inputs: ['popup/index.html', SIDE_PANEL_PAGE_PATH],
  })
  expect(pages.inputs).not.toContain('popup/panel.html')
  expect(plan.layout(ExtensionPageBuild.LoginPicker)).toEqual({
    root: 'src/login-picker',
    outDir: 'login-picker',
    output: ExtensionPageOutput.Owned,
    inputs: ['index.html'],
  })
  expect(plan.layout(ExtensionPageBuild.PersonalPicker)).toEqual({
    root: 'src/personal-picker',
    outDir: 'personal-picker',
    output: ExtensionPageOutput.Owned,
    inputs: ['index.html'],
  })
})

test('only the tab and side panel share the workers’ exact WASM paths', () => {
  const plan = new ExtensionPageBuildPlan()
  const vault = ['nook_wasm_bg.wasm']
  const companion = ['nook_companion_wasm_bg.wasm']
  expect(plan.assetFileName(ExtensionPageBuild.Pages, vault)).toBe(
    'background/nook_wasm_bg.wasm',
  )
  expect(plan.assetFileName(ExtensionPageBuild.Pages, companion)).toBe(
    'content/nook_companion_wasm_bg.wasm',
  )
  const hashed = 'assets/[name]-[hash].[ext]'
  for (const picker of [
    ExtensionPageBuild.LoginPicker,
    ExtensionPageBuild.PersonalPicker,
  ]) {
    expect(plan.assetFileName(picker, vault)).toBe(hashed)
    expect(plan.assetFileName(picker, companion)).toBe(hashed)
  }
  expect(plan.assetFileName(ExtensionPageBuild.Pages, ['other.wasm'])).toBe(
    hashed,
  )
})
