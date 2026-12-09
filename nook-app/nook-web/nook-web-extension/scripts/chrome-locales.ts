import { cp } from 'node:fs/promises'
import { join } from 'node:path'

/** Package the native Chrome resources emitted by the Rust localization tool. */
export async function copyChromeLocales(distDir: string): Promise<void> {
  await cp(
    join(import.meta.dir, '../src/generated/_locales'),
    join(distDir, '_locales'),
    { recursive: true },
  )
}
