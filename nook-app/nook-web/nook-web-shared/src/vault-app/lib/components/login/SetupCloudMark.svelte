<script lang="ts">
  import { Database } from '@lucide/svelte'
  import ICloudMark from '../provider-marks/ICloudMark.svelte'
  import { SetupCloudBrand } from './setup-cloud-service'
  let { brand }: { brand: SetupCloudBrand } = $props()
</script>

{#if brand === SetupCloudBrand.Drive}
  <svg width="29" height="29" viewBox="0 0 32 28" aria-hidden="true">
    <path fill="#34a853" d="M11 1h10L6 27 1 18z" />
    <path fill="#fbbc04" d="M11 1h10l10 17H21z" />
    <path fill="#4285f4" d="M11 18h20l-5 9H6z" />
  </svg>
{:else if brand === SetupCloudBrand.ICloud}
  <ICloudMark class="size-8 text-sky-500" />
{:else if brand === SetupCloudBrand.GitHub}
  <svg viewBox="0 0 24 24" width="29" height="29" aria-hidden="true">
    <path
      fill="currentColor"
      d="M12 .75C5.8.75.75 5.8.75 12c0 5 3.22 9.23 7.7 10.72.56.1.77-.24.77-.54l-.02-2.1c-3.13.68-3.79-1.33-3.79-1.33-.51-1.3-1.25-1.65-1.25-1.65-1.02-.7.08-.69.08-.69 1.13.08 1.72 1.16 1.72 1.16 1 1.72 2.63 1.22 3.27.93.1-.72.39-1.22.71-1.5-2.5-.29-5.13-1.25-5.13-5.56 0-1.23.44-2.23 1.16-3.02-.12-.29-.5-1.43.11-2.98 0 0 .95-.3 3.1 1.15.9-.25 1.86-.37 2.82-.38.95.01 1.91.13 2.8.38 2.16-1.46 3.1-1.15 3.1-1.15.62 1.55.24 2.69.12 2.98.72.79 1.16 1.79 1.16 3.02 0 4.32-2.63 5.27-5.15 5.55.4.35.76 1.04.76 2.1v3.09c0 .3.2.65.78.54A11.25 11.25 0 0 0 23.25 12C23.25 5.8 18.2.75 12 .75Z"
    />
  </svg>
{:else}
  <Database size={29} strokeWidth={1.6} aria-hidden="true" />
{/if}
