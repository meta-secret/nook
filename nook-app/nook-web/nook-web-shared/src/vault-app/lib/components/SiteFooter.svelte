<script lang="ts">
  import { ApplicationRoutePresentation } from '$lib/content/legal'

  import type { VaultState } from '$lib/vault.svelte'
  import { I18N_KEYS } from '../../../generated/i18n-keys'

  let { vault, menu = false }: { vault: VaultState; menu?: boolean } = $props()
  const linkClass = $derived(menu
    ? 'flex min-h-11 items-center justify-center rounded-md text-sm text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring'
    : 'underline-offset-4 hover:text-foreground hover:underline')
</script>

{#snippet links()}
  <a
    href={new ApplicationRoutePresentation('/').appPath()}
    class={linkClass}
    data-testid="footer-about-link"
  >
    {vault.t(I18N_KEYS.WorkspaceMobileAbout)}
  </a>
  {#if !menu}<span aria-hidden="true">·</span>{/if}
  <a
    href={new ApplicationRoutePresentation('/privacy.html').appPath()}
    class={linkClass}
    data-testid="footer-privacy-link"
  >
    {vault.t(I18N_KEYS.WorkspaceMobilePrivacy)}
  </a>
  {#if !menu}<span aria-hidden="true">·</span>{/if}
  <a
    href={new ApplicationRoutePresentation('/terms.html').appPath()}
    class={linkClass}
    data-testid="footer-terms-link"
  >
    {vault.t(I18N_KEYS.WorkspaceMobileTerms)}
  </a>
  {#if !menu}<span aria-hidden="true">·</span>{/if}
  <a
    href="https://github.com/meta-secret/nook"
    target="_blank"
    rel="noreferrer"
    class={linkClass}
    data-testid="footer-github-link"
  >
    GitHub
  </a>
{/snippet}

{#if menu}
  <div class="mt-3 grid grid-cols-2 gap-1 border-t border-border pt-2">
    {@render links()}
  </div>
{:else}
  <footer
    class="mx-auto flex max-w-5xl sm:mt-6 flex-wrap items-center justify-center gap-x-3 gap-y-1 px-4 pb-6 text-xs text-muted-foreground sm:px-6"
    data-testid="site-footer"
  >
    {@render links()}
  </footer>
{/if}
