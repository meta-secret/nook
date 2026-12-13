<script lang="ts">
  import type { VaultState } from '$lib/vault.svelte'
  import type { ExtensionConnectRequest } from '$lib/extension/connect'
  import type { KeyringCardView } from '$lib/components/keyrings/keyring-card-model'

  let {
    vault,
    request,
    card,
    busy = false,
    onUnlock,
  }: {
    vault: VaultState
    request: ExtensionConnectRequest
    card: KeyringCardView
    busy?: boolean
    onUnlock: () => void
  } = $props()

  const disabled = $derived(Boolean(vault && request && card && onUnlock))
</script>

<div aria-hidden="true" data-disabled={disabled} data-busy={busy} hidden></div>
