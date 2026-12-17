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
  class="setup-dock-back inline-flex min-h-11 min-w-11 max-w-full w-fit items-center justify-self-start gap-2 rounded-[var(--button-radius-compact)] border-0 bg-transparent pe-2 text-start text-sm font-medium text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground disabled:opacity-55"
  data-testid={testId}
  {disabled}
  onclick={onBack}
>
  <ArrowLeft aria-hidden="true" class="shrink-0" size={18} />
  {label}
</Button>
