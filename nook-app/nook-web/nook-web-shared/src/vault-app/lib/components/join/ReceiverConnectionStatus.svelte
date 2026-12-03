<script lang="ts">
  import { RefreshCw } from '@lucide/svelte'

  let {
    message,
    testId = 'receiver-connection-status',
  }: { message: string; testId?: string } = $props()
</script>

<p
  role="status"
  aria-atomic="true"
  class="flex items-center gap-2 text-sm text-foreground"
  data-testid={testId}
>
  <RefreshCw
    aria-hidden="true"
    class="size-4 shrink-0 motion-safe:animate-spin"
  />
  {message}
</p>
