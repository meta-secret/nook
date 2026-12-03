<script lang="ts">
  import { RefreshCw } from '@lucide/svelte'
  import QRCodeStyling from 'qr-code-styling'
  import { EnrollmentQrPresentation } from '$lib/enrollment/qr'

  let {
    enrollmentLink,
    loadingLabel,
    fallbackLabel,
    label,
    dense = false,
  }: {
    enrollmentLink: string
    loadingLabel: string
    fallbackLabel: string
    label?: string
    dense?: boolean
  } = $props()

  let isReady = $state(false)
  function mountQr(element: HTMLDivElement) {
    const optionsRequest: ConstructorParameters<
      typeof EnrollmentQrPresentation
    >[0] = {
      enrollmentLink,
      dense,
    }
    const { options } = new EnrollmentQrPresentation(optionsRequest)
    const instance = new QRCodeStyling(options)
    instance.append(element)
    isReady = true

    return () => {
      element.replaceChildren()
      isReady = false
    }
  }
</script>

{#if EnrollmentQrPresentation.fits(enrollmentLink)}
  <div
    class="enrollment-qr-surface relative flex aspect-square w-full max-w-[360px] items-center justify-center bg-white p-[6%]"
    data-testid="enrollment-qr"
    role="img"
    aria-label={label || loadingLabel}
  >
    <div
      {@attach mountQr}
      class="h-full w-full bg-white [&_svg]:block [&_svg]:h-full [&_svg]:w-full"
      aria-hidden="true"
    ></div>

    {#if !isReady}
      <div
        class="absolute inset-2 flex flex-col items-center justify-center gap-2 rounded-lg border border-border bg-muted/20"
        data-testid="enrollment-qr-loading"
        role="status"
        aria-live="polite"
      >
        <RefreshCw class="size-8 animate-spin text-muted-foreground" />
        <span class="text-xs text-muted-foreground">{loadingLabel}</span>
      </div>
    {/if}
  </div>
{:else}
  <p role="status" class="self-center text-sm">{fallbackLabel}</p>
{/if}

<style>
  /*
   * QR scanners need dark modules on a light quiet zone. Mobile browsers that
   * force dark mode otherwise darken the SVG white fill and hide the pattern.
   */
  .enrollment-qr-surface {
    color-scheme: light;
    background-color: #ffffff;
  }

  .enrollment-qr-surface :global(svg) {
    color-scheme: light;
    background-color: #ffffff;
    forced-color-adjust: none;
  }
</style>
