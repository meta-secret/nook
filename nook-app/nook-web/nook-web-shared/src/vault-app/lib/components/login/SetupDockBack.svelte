<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { ArrowLeft } from '@lucide/svelte'

  let {
    label,
    testId,
    disabled = false,
    onBack,
  }: {
    label: string
    testId: string
    disabled?: boolean
    onBack: () => void
  } = $props()
</script>

<Button
  variant="plain"
  class="setup-dock-back"
  data-testid={testId}
  {disabled}
  onclick={onBack}
>
  <ArrowLeft aria-hidden="true" size={15} />
  {label}
</Button>
