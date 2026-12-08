<script lang="ts">
  import { ApplicationPath } from '$lib/runtime/routes'
  import { LogoSize } from './nook-logo-state'

  let { size = LogoSize.Small, alt = 'Nook' }: {
    size?: LogoSize
    alt?: string
  } = $props()
</script>

<img
  src={ApplicationPath.current.link('/nook-cipher-rotor.webp')}
  {alt}
  class="shrink-0 object-contain {size === LogoSize.Medium ? 'size-14' : 'size-10'}"
  data-testid="nook-logo"
/>
