<script lang="ts">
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

<button
  type="button"
  class="setup-dock-back"
  data-testid={testId}
  {disabled}
  onclick={onBack}
>
  <ArrowLeft aria-hidden="true" size={15} />
  {label}
</button>
