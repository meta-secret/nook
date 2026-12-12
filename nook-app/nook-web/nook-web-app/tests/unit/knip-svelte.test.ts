import { expect, test } from 'vitest'
import config from '../../../knip'

test('Knip ignores scripts in comments, template comments and CSS', () => {
  const code = config.compilers.svelte(`
    <!-- <script>import './disabled'</script> -->
    <section>
      <!-- <Dialog.Unused /> -->
      { /* LogoSize.Unused */ item.title }
    </section>
    <style>
      section.hidden { color: red }
    </style>
  `)

  expect(code).toBe('item.title;')
})

test('Knip sees both typed scripts and template-only members', () => {
  const code = config.compilers.svelte(`
    <script module lang="ts">
      import { LogoSize } from './logo'
      export const initial: LogoSize = LogoSize.Large
    </script>
    <script lang="ts">
      import * as Dialog from './dialog'
      import * as Select from './select'
      const size: LogoSize = initial
    </script>
    <Dialog.Content>
      <Select.Root value={size} />
      {LogoSize.Small}
    </Dialog.Content>
  `)

  expect(code).toContain('./logo')
  expect(code).toContain('LogoSize.Large')
  expect(code).toContain('./dialog')
  expect(code).toContain('./select')
  expect(code).toContain('size: LogoSize = initial')
  expect(code).toContain('Dialog.Content;')
  expect(code).toContain('Select.Root;')
  expect(code).toContain('LogoSize.Small;')
})

test('Knip surfaces malformed component syntax', () => {
  expect(() => config.compilers.svelte('<script>const = </script>')).toThrow()
})
