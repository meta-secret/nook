import { basename } from 'node:path'
import {
  ExtensionReleaseChannel,
  type ExtensionChannel,
} from './channel-identity'
import { SIDE_PANEL_PAGE_PATH } from '../src/lib/side-panel-page-path'

export enum ExtensionDiagnosticBuildAvailability {
  Disabled = 'disabled',
  Enabled = 'enabled',
}

export type ExtensionDiagnosticBuildRequest = {
  readonly channel: ExtensionChannel
  /** The build's `NOOK_EXTENSION_DIAGNOSTICS` value, empty when unset. */
  readonly requested: string
}

/**
 * Owns the build-time gate for the console detector trace. The trace logs on
 * every page scan, so it stays off unless a non-production build asks for it
 * with `NOOK_EXTENSION_DIAGNOSTICS=enabled`.
 */
export class ExtensionDiagnosticBuildPolicy {
  availability({
    channel,
    requested,
  }: ExtensionDiagnosticBuildRequest): ExtensionDiagnosticBuildAvailability {
    return channel !== ExtensionReleaseChannel.Production &&
      requested === ExtensionDiagnosticBuildAvailability.Enabled
      ? ExtensionDiagnosticBuildAvailability.Enabled
      : ExtensionDiagnosticBuildAvailability.Disabled
  }
}

export enum ExtensionEntrypointBuildFormat {
  Classic = 'iife',
  Module = 'esm',
}

type ExtensionEntrypointBuildFormatArgs = {
  entrypoint: string
}

export class ExtensionEntrypointBuildPolicy {
  format({
    entrypoint,
  }: ExtensionEntrypointBuildFormatArgs): ExtensionEntrypointBuildFormat {
    if (entrypoint.includes('/content/')) {
      return ExtensionEntrypointBuildFormat.Classic
    }
    return ExtensionEntrypointBuildFormat.Module
  }
}

export const extensionEntrypointBuildPolicy =
  new ExtensionEntrypointBuildPolicy()

/** The extension's Vite page builds. */
export enum ExtensionPageBuild {
  /** The Nook tab and the side panel: one build, so the package holds one
   * copy of each WASM binary they load. */
  Pages = 'pages',
  /** The in-page login picker, web-accessible on its own path. */
  LoginPicker = 'login-picker',
  /** The in-page personal-data picker, web-accessible on its own path. */
  PersonalPicker = 'personal-picker',
}

/** Whether a page build owns its output directory or shares it. */
export enum ExtensionPageOutput {
  /** Emptied before the build: nothing else writes there. */
  Owned = 'owned',
  /** The package root: other builds write beside it in parallel. */
  Shared = 'shared',
}

export type ExtensionPageBuildLayout = {
  /** Vite root, relative to the extension package. */
  readonly root: string
  /** Output directory, relative to dist. */
  readonly outDir: string
  readonly output: ExtensionPageOutput
  /** HTML entries relative to the root; each is emitted at that same path. */
  readonly inputs: readonly string[]
}

/** Where each extension page is built from and emitted to. */
export class ExtensionPageBuildPlan {
  static readonly NOOK_TAB_PAGE_PATH = 'popup/index.html'

  // The tab and side panel share these binaries with the workers. The
  // web-accessible pickers keep their own assets under their own paths.
  readonly sharedWasm = [
    {
      source: 'src/vault-app/lib/nook-wasm/nook_wasm_bg.wasm',
      destination: 'background/nook_wasm_bg.wasm',
    },
    {
      source: 'src/extension/nook-companion-wasm/nook_companion_wasm_bg.wasm',
      destination: 'content/nook_companion_wasm_bg.wasm',
    },
  ] as const

  assetFileName(build: ExtensionPageBuild, names: readonly string[]): string {
    if (build === ExtensionPageBuild.Pages) {
      for (const { source, destination } of this.sharedWasm) {
        if (names.includes(basename(source))) return destination
      }
    }
    return 'assets/[name]-[hash].[ext]'
  }

  layout(build: ExtensionPageBuild): ExtensionPageBuildLayout {
    switch (build) {
      case ExtensionPageBuild.Pages:
        return {
          root: 'src',
          outDir: '',
          output: ExtensionPageOutput.Shared,
          inputs: [
            ExtensionPageBuildPlan.NOOK_TAB_PAGE_PATH,
            // The manifest's side_panel.default_path and the service
            // worker's side-panel sender check use this same path.
            SIDE_PANEL_PAGE_PATH,
          ],
        }
      case ExtensionPageBuild.LoginPicker:
        return {
          root: 'src/login-picker',
          outDir: 'login-picker',
          output: ExtensionPageOutput.Owned,
          inputs: ['index.html'],
        }
      case ExtensionPageBuild.PersonalPicker:
        return {
          root: 'src/personal-picker',
          outDir: 'personal-picker',
          output: ExtensionPageOutput.Owned,
          inputs: ['index.html'],
        }
    }
  }
}
