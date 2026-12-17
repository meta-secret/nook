<script lang="ts">
  import { CircleCheck } from '@lucide/svelte'

  let { label, visible = false }: { label: string; visible?: boolean } = $props()
</script>

<p
  class={visible
    ? 'flex items-center gap-2 text-sm font-medium text-muted-foreground [overflow-wrap:anywhere]'
    : 'sr-only'}
  data-testid="first-run-milestone"
>
  <CircleCheck class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
  {label}
</p>
