<script lang="ts">
  import { onMount } from 'svelte'
  import {
    DeviceProtectionStatus,
    NookIdentityLocalAccessKind,
  } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { IdentityDirectoryLoadKind } from '../devices-access/identity-directory-view'
  import { IdentityDirectoryLoader } from '../identities/identity-directory-loader.svelte'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()
  // The reservation may belong to a different account or provider.
  onMount(() => {
    if (vault.hasManager) void new IdentityDirectoryLoader(vault).reload()
  })
  const separate = $derived(
    vault.deviceProtectionLockedStatus === DeviceProtectionStatus.Passkey &&
      vault.identityDirectory.kind === IdentityDirectoryLoadKind.Ready &&
      vault.identityDirectory.view.identities.some(
        (entry) =>
          entry.localAccess === NookIdentityLocalAccessKind.CurrentBrowser &&
          entry.pendingJoin,
      ),
  )
</script>

{#if separate}
  <p class="mb-3 text-sm text-muted-foreground" role="status">
    {vault.t(I18N_KEYS.WorkspaceSeparateKeyNotice)}
  </p>
{/if}
