<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { onDestroy } from 'svelte'
  import { Copy } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { SentinelRequestClipboard } from './sentinel-dashboard-actions'

  let { vault, payload }: { vault: VaultState; payload: string } = $props()
  let copied = $state(false)
  let timer: ReturnType<typeof setTimeout> | false = false
  onDestroy(() => {
    if (timer !== false) clearTimeout(timer)
  })

  function copyDelivery() {
    const options: ConstructorParameters<typeof SentinelRequestClipboard>[0] = {
      request: payload,
      onCopied: () => {
        if (timer !== false) clearTimeout(timer)
        copied = true
        timer = setTimeout(() => (copied = false), 1500)
      },
      onFailure: () => {
        vault.errorMsg = vault.t(I18N_KEYS.LoginSentinelGenesisCopyFailed)
      },
    }
    return new SentinelRequestClipboard(options).execute()
  }
</script>

<Button
  variant="terminal"
  class="inline-flex items-center gap-2 border-current/30"
  data-testid="sentinel-genesis-copy-delivery"
  onclick={() => void copyDelivery()}
>
  <Copy class="size-4" />
  {vault.t(copied ? I18N_KEYS.CommonCopied : I18N_KEYS.CommonCopy)}
</Button>
