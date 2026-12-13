<script lang="ts">
  import { onMount } from 'svelte'
  import {
    DeviceProtectionStatus,
    NookKeyringLocalAccessKind,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { KeyringDirectoryLoadKind } from '../devices-access/keyring-directory-view'
  import { KeyringDirectoryLoader } from '../keyrings/keyring-directory-loader.svelte'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()
  // The reservation may belong to a different account or provider.
  onMount(() => {
    if (vault.hasManager) void new KeyringDirectoryLoader(vault).reload()
  })
  const separate = $derived(
    vault.deviceProtectionLockedStatus === DeviceProtectionStatus.Passkey &&
      vault.keyringDirectory.kind === KeyringDirectoryLoadKind.Ready &&
      vault.keyringDirectory.view.keyrings.some(
        (entry) =>
          entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser &&
          entry.pendingJoin,
      ),
  )
</script>

{#if separate}
  <p class="mb-3 text-sm text-muted-foreground" role="status">
    {vault.t(I18N_KEYS.WorkspaceSeparateKeyNotice)}
  </p>
{/if}
