<script lang="ts">
  import SetupCloudMark from './SetupCloudMark.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import { SetupCloudBrand } from './setup-cloud-service'

  let { brand }: { brand: SetupCloudBrand | false } = $props()
</script>

<span class="art" aria-hidden="true">
  <VaultPictogram kind={PictogramKind.Cloud} />
  <span class="marks">
    {#if brand}
      <SetupCloudMark {brand} />
    {:else}
      <SetupCloudMark brand={SetupCloudBrand.Drive} />
      <span class="divider"></span>
      <SetupCloudMark brand={SetupCloudBrand.S3} />
    {/if}
  </span>
</span>

<style>
  .art {
    position: relative;
    align-self: center;
    width: var(--cloud-size);
    display: grid;
    color: light-dark(var(--foreground), var(--primary));
    transition:
      transform 180ms ease,
      opacity 280ms ease;
  }
  .art > :global(svg) {
    width: 100%;
    height: auto;
  }
  .marks {
    position: absolute;
    inset: 47% 0 13%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--dot-pitch);
  }
  .marks :global(svg) {
    width: 19%;
    height: auto;
  }
  .marks :global(svg:only-child) {
    width: 22%;
  }
  .divider {
    height: 65%;
    border-inline-start: 1px dotted currentColor;
  }
  :global(.location-trigger:is(:hover, :focus-visible, [aria-expanded='true']))
    .art {
    transform: scale(1.06);
  }
  :global(.location-trigger:is(:hover, :focus-visible, [aria-expanded='true']))
    .marks
    :global(.lucide-database) {
    color: var(--setup-emphasis, #fc6701);
  }
  :global(.locations.offline) .art {
    opacity: 0;
  }
  @media (prefers-reduced-motion: reduce) {
    .art {
      transition: none;
    }
  }
</style>
