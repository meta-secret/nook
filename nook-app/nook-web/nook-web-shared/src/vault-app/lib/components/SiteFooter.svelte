<script lang="ts">
  import { configured_vault_application_is_simple } from '$app-wasm'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { simpleReleaseArchive } from '$lib/app/release-archive'
  import type { VaultState } from '$lib/vault.svelte'
  import { ApplicationRoutePresentation } from '$lib/content/legal'

  let { vault }: { vault: VaultState } = $props()
  const isSimple = configured_vault_application_is_simple()
</script>

<footer
  class="mx-auto flex max-w-5xl sm:mt-6 flex-wrap items-center justify-center gap-x-3 gap-y-1 px-4 pb-6 text-xs text-muted-foreground sm:px-6"
  data-testid="site-footer"
>
  {#if isSimple}
    {#await simpleReleaseArchive.available() then available}
      {#if available}
        <a
          href={simpleReleaseArchive.localizedHref(vault.locale)}
          referrerpolicy="no-referrer"
          class="underline-offset-4 hover:text-foreground hover:underline"
          data-testid="footer-releases-link"
          >{vault.t(I18N_KEYS.ReleaseCatalogTitle)}</a
        >
        <span aria-hidden="true">·</span>
      {/if}
    {/await}
  {/if}
  <a
    href={new ApplicationRoutePresentation('/').appPath()}
    class="underline-offset-4 hover:text-foreground hover:underline"
    data-testid="footer-about-link"
  >
    About
  </a>
  <span aria-hidden="true">·</span>
  <a
    href={new ApplicationRoutePresentation('/privacy.html').appPath()}
    class="underline-offset-4 hover:text-foreground hover:underline"
    data-testid="footer-privacy-link"
  >
    Privacy
  </a>
  <span aria-hidden="true">·</span>
  <a
    href={new ApplicationRoutePresentation('/terms.html').appPath()}
    class="underline-offset-4 hover:text-foreground hover:underline"
    data-testid="footer-terms-link"
  >
    Terms
  </a>
  <span aria-hidden="true">·</span>
  <a
    href="https://github.com/meta-secret/nook"
    target="_blank"
    rel="noreferrer"
    class="underline-offset-4 hover:text-foreground hover:underline"
    data-testid="footer-github-link"
  >
    GitHub
  </a>
</footer>
