<script lang="ts">
  import { ArrowRight, Laptop, Smartphone } from '@lucide/svelte'
  import GoogleDriveMark from '$lib/components/provider-marks/GoogleDriveMark.svelte'

  let { email }: { email: string } = $props()
</script>

<span
  class="inline-flex shrink-0 items-center gap-1 text-muted-foreground"
  aria-hidden="true"
>
  <Laptop size={18} />
  <ArrowRight size={12} />
  <GoogleDriveMark class="size-5 text-foreground" />
  <ArrowRight size={12} />
  <Smartphone size={17} />
</span>
<bdi
  class="min-w-0 text-sm font-semibold text-foreground [overflow-wrap:anywhere]"
  >{email}</bdi
>
