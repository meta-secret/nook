import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Plugin } from 'vite'

/** A browser realm keeps its initialized WASM instance through component HMR.
 * The task stamps both generated packages only after a successful source build. */
export function localWasmReload(): Plugin {
  return {
    name: 'local-wasm-reload',
    configureServer(server) {
      const stamp = resolve(
        server.config.root,
        '../nook-web-shared/src/vault-app/lib/nook-wasm/.wasm-source-sha256',
      )
      let active = readFileSync(stamp, 'utf8')
      server.watcher.add(stamp)
      const reloadCompletedBuild = (file: string) => {
        if (file !== stamp) return
        const completed = readFileSync(stamp, 'utf8')
        if (completed && completed !== active) {
          active = completed
          server.ws.send({ type: 'full-reload' })
        }
      }
      server.watcher.on('add', reloadCompletedBuild)
      server.watcher.on('change', reloadCompletedBuild)
    },
  }
}
