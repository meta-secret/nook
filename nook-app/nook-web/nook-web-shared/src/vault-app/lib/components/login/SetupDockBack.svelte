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
  class="setup-dock-back inline-flex size-11 shrink-0 items-center justify-center justify-self-start rounded-[var(--button-radius-compact)] border-2 border-dotted border-foreground/60 bg-transparent text-foreground hover:border-foreground hover:bg-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-foreground disabled:opacity-55"
  title={label}
  data-testid={testId}
  {disabled}
  onclick={onBack}
>
  <ArrowLeft aria-hidden="true" class="shrink-0" size={22} />
  <span class="sr-only">{label}</span>
</Button>
