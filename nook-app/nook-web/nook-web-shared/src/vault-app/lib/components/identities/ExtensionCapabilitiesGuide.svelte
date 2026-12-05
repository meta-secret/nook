<script lang="ts">
  import { BookOpen, ChevronDown } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import illustrations from './extension-capabilities.jpg'

  let { vault }: { vault: VaultState } = $props()

  const features = [
    {
      title: I18N_KEYS.IdentityProtectionExtensionSaveTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionSaveDetail,
      position: 'left',
    },
    {
      title: I18N_KEYS.IdentityProtectionExtensionGenerateTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionGenerateDetail,
      position: 'center',
    },
    {
      title: I18N_KEYS.IdentityProtectionExtensionPasskeyTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionPasskeyDetail,
      position: 'right',
    },
  ]
</script>

<details class="min-w-0 border-t border-border">
  <summary class="flex min-h-11 cursor-pointer list-none items-center gap-2 rounded text-sm font-medium text-foreground hover:underline focus-visible:outline-2 focus-visible:outline-ring">
    <BookOpen class="size-4 shrink-0" aria-hidden="true" />
    <span>{vault.t(I18N_KEYS.IdentityProtectionExtensionMoreTitle)}</span>
    <ChevronDown class="indicator ms-auto size-4 shrink-0" aria-hidden="true" />
  </summary>
  <div class="guide">
    {#each features as feature (feature.title)}
      <figure class="feature">
        <img
          src={illustrations}
          width="400"
          height="400"
          loading="lazy"
          alt=""
          class="illustration"
          style:object-position={feature.position}
        />
        <figcaption class="grid min-w-0 content-center gap-1.5">
          <h5 class="text-sm font-semibold text-foreground">{vault.t(feature.title)}</h5>
          <p class="text-sm leading-relaxed text-muted-foreground">{vault.t(feature.detail)}</p>
        </figcaption>
      </figure>
    {/each}
  </div>
</details>

<style>
  summary::-webkit-details-marker { display: none; }
  details[open] :global(.indicator) { transform: rotate(180deg); }
  .guide { container-type: inline-size; }
  .feature {
    display: grid;
    grid-template-columns: minmax(6.5rem, 32%) minmax(0, 1fr);
    align-items: center;
    gap: 1rem;
    padding-block: 0.75rem;
    overflow-wrap: anywhere;
  }
  .feature + .feature { border-top: 1px solid var(--border); }
  .illustration {
    width: 100%;
    max-width: 12rem;
    height: auto;
    aspect-ratio: 1;
    object-fit: cover;
    border-radius: 0.5rem;
  }
  @container (width < 18rem) {
    .feature { grid-template-columns: 1fr; gap: 0.5rem; }
    .illustration { max-width: 10rem; }
  }
</style>
