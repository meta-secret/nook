<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { ButtonVariant } from '$lib/components/ui/button/button-variants'
  import { onDestroy } from 'svelte'
  import { Copy } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { SentinelRequestClipboard } from './sentinel-dashboard-actions'

  let { vault, payload, testId, variant, class: className }: {
    vault: VaultState
    payload: string
    testId: string
    variant: NonNullable<ButtonVariant>
    class: string
  } = $props()
  let copied = $state(false)
  let cancelFeedback: () => void = () => {}
  onDestroy(() => cancelFeedback())

  function copyPayload() {
    const options: ConstructorParameters<typeof SentinelRequestClipboard>[0] = {
      request: payload,
      onCopied: () => {
        cancelFeedback()
        copied = true
        const timer = setTimeout(() => (copied = false), 1500)
        cancelFeedback = () => clearTimeout(timer)
      },
      onFailure: () => {
        vault.errorMsg = vault.t(I18N_KEYS.LoginSentinelGenesisCopyFailed)
      },
    }
    return new SentinelRequestClipboard(options).execute()
  }
</script>

<Button
  {variant}
  class={className}
  data-testid={testId}
  onclick={() => void copyPayload()}
>
  <Copy class="size-4" />
  {vault.t(copied ? I18N_KEYS.CommonCopied : I18N_KEYS.CommonCopy)}
</Button>
