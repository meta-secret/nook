<script lang="ts">
  import { RefreshCw } from '@lucide/svelte'

  let { message }: { message: string } = $props()
</script>

<p
  role="status"
  aria-atomic="true"
  class="flex items-center gap-2 text-sm text-foreground"
  data-testid="receiver-connection-status"
>
  <RefreshCw aria-hidden="true" class="size-4 shrink-0 motion-safe:animate-spin" />
  {message}
</p>
