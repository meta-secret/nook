<!-- The body of every screen the three shells share. The shell supplies the
header and decides whether a tab bar shows. -->
<script lang="ts">
  import AddSecretPage from './AddSecretPage.svelte'
  import KeysPage from './KeysPage.svelte'
  import MorePage from './MorePage.svelte'
  import RecoveryPage from './RecoveryPage.svelte'
  import SecretPage from './SecretPage.svelte'
  import SyncPage from './SyncPage.svelte'
  import { Screen } from './model'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

{#if shell.screen === Screen.Sync}
  <SyncPage {shell} />
{:else if shell.screen === Screen.Keys}
  <KeysPage {shell} />
{:else if shell.screen === Screen.More}
  <MorePage {shell} />
{:else if shell.screen === Screen.AddSecret}
  <AddSecretPage {shell} />
{:else if shell.screen === Screen.Secret}
  <SecretPage {shell} />
{:else if shell.screen === Screen.Recovery}
  <RecoveryPage {shell} />
{/if}
