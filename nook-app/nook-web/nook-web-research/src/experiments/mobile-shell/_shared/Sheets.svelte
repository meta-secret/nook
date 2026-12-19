<!-- The open bottom sheet, if any, over whatever screen is showing. -->
<script lang="ts">
  import DeleteSheet from './DeleteSheet.svelte'
  import KeyringSheet from './KeyringSheet.svelte'
  import MenuSheet from './MenuSheet.svelte'
  import { importSources, vaultActions } from './menu'
  import { Sheet } from './model'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

{#if shell.sheet === Sheet.Keyrings}
  <KeyringSheet {shell} />
{:else if shell.sheet === Sheet.Delete}
  <DeleteSheet {shell} />
{:else if shell.sheet === Sheet.Import}
  <MenuSheet
    {shell}
    eyebrow="Import into {shell.vault.name}"
    title="Where from?"
    testid="import-sheet"
    items={importSources}
  />
{:else if shell.sheet === Sheet.VaultMenu}
  <MenuSheet
    {shell}
    eyebrow="Vault · {shell.vault.name}"
    title="Vault actions"
    testid="vault-menu-sheet"
    items={vaultActions}
  />
{/if}
