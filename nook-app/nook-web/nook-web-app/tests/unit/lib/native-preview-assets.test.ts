// @vitest-environment node
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { preview } from 'vite'
import { expect, test, vi } from 'vitest'
import { installNativePreviewAssets } from '../../../../nook-web-shared/native-preview-assets'
import { immutableAssetCacheControl } from '../../../../nook-web-shared/src/vault-app/security-headers'

test('serves the same fingerprinted WASM under the mounted preview for compressed and identity clients', async () => {
  const root = await mkdtemp(join(tmpdir(), 'nook-preview-assets-'))
  const directory = join(root, 'dist/simple/assets')
  const name = 'nook_wasm_bg-X123abcd.wasm'
  const bytes = Buffer.from([0, 97, 115, 109, 1, 0, 0, 0])
  vi.stubEnv('NOOK_NATIVE_PREVIEW_ASSETS', '1')
  try {
    await mkdir(directory, { recursive: true })
    await writeFile(join(directory, name), bytes)
    await writeFile(join(root, 'dist/index.html'), '<!doctype html>')
    const server = await preview({
      configFile: false,
      root,
      base: '/release/',
      preview: { host: '127.0.0.1', port: 0 },
      plugins: [
        {
          name: 'native-assets',
          configurePreviewServer: installNativePreviewAssets,
        },
      ],
    })
    try {
      const listener = server.httpServer.address()
      if (!listener || typeof listener === 'string')
        throw new Error('Missing HTTP listener')
      const url = `http://127.0.0.1:${listener.port}/release/simple/assets/${name}`
      const get = (encoding: string) =>
        fetch(url, { headers: { 'Accept-Encoding': encoding } })
      const compressed = await get('br;q=1, gzip;q=0.8')
      expect(compressed.headers.get('content-encoding')).toBe('gzip')
      expect(compressed.headers.get('cache-control')).toBe(
        immutableAssetCacheControl,
      )
      expect(compressed.headers.get('content-type')).toBe('application/wasm')
      expect(Buffer.from(await compressed.arrayBuffer())).toEqual(bytes)
      const identity = await get('*;q=1, gzip;q=0')
      expect(identity.headers.has('content-encoding')).toBe(false)
      expect(Buffer.from(await identity.arrayBuffer())).toEqual(bytes)
      const range = await fetch(url, { headers: { Range: 'bytes=0-3' } })
      expect(range.status).toBe(206)
      expect(Buffer.from(await range.arrayBuffer())).toEqual(
        bytes.subarray(0, 4),
      )
      const shell = await fetch(new URL('/release/index.html', url))
      expect(shell.headers.get('cache-control')).not.toBe(
        immutableAssetCacheControl,
      )
      await shell.text()
    } finally {
      await server.close()
    }
  } finally {
    vi.unstubAllEnvs()
    await rm(root, { recursive: true, force: true })
  }
})
