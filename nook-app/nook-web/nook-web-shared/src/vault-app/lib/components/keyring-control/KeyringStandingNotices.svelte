<!--
What blocks this installation from adding devices: removed from the
keyring. Shown above the Devices page and the add-device flow.
-->
<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringStandingPresentation } from './keyring-standing'

  let { vault }: { vault: VaultState } = $props()

  const standing = $derived(
    new KeyringStandingPresentation(vault.keyringControl.snapshot),
  )
</script>

{#if standing.isRevoked()}
  <div
    class="nk-banner nk-banner-warning p-3 text-sm text-foreground"
    data-testid="keyring-revoked-banner"
  >
    {vault.t(I18N_KEYS.IdentityControlRevoked)}
  </div>
{/if}
