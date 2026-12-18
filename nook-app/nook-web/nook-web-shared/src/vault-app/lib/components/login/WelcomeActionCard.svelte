<script lang="ts">
  import type { Snippet } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import { ChevronRight } from '@lucide/svelte'

  let {
    id,
    testId = id,
    title,
    hint,
    disabled,
    onclick,
    children,
  }: {
    id: string
    testId?: string
    title: string
    hint: string
    disabled: boolean
    onclick: () => void
    children: Snippet
  } = $props()
</script>

<Button
  variant="plain"
  class="flex min-h-16 w-full items-center gap-3 rounded-[var(--button-radius-compact)] bg-[var(--recess)] px-4 py-4 text-start transition-shadow hover:enabled:shadow-[inset_0_0_0_1px_var(--dim)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring disabled:opacity-50"
  {id}
  data-testid={testId}
  aria-labelledby={id + '-label'}
  aria-describedby={id + '-hint'}
  {disabled}
  {onclick}
>
  <span class="shrink-0 self-start text-muted-foreground" aria-hidden="true">{@render children()}</span>
  <span class="min-w-0 flex-1">
    <span id={id + '-label'} class="block text-base font-semibold leading-snug">{title}</span>
    <span id={id + '-hint'} class="mt-1 block text-sm leading-5 text-muted-foreground">{hint}</span>
  </span>
  <ChevronRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
</Button>
