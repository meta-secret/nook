<script lang="ts">
  import brandMark from './nook-brand-mark.webp'
  import { LogoSize } from './nook-logo-state'

  let { size = LogoSize.Small, alt = 'Nook' }: {
    size?: LogoSize
    alt?: string
  } = $props()
</script>

<img
  src={brandMark}
  {alt}
  class="shrink-0 object-contain {size === LogoSize.Medium ? 'size-14' : 'size-10'}"
  data-testid="nook-logo"
/>
