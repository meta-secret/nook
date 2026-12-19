<script lang="ts">
  import { tick, type Snippet } from 'svelte'

  let { children }: { children: Snippet } = $props()

  const previous = document.activeElement

  // Keep the caller mounted so its draft and pending request survive Back.
  // A second page (authorization during Sentinel setup) covers only the first.
  function enter(page: HTMLElement) {
    const content = page.closest('[data-page-content]')
    if (content && page.parentElement !== content) content.append(page)
    if (!page.contains(document.activeElement)) page.focus()
    return () => {
      page.remove()
      void tick().then(() => {
        if (previous instanceof HTMLElement && previous.isConnected &&
            document.activeElement === document.body) previous.focus()
      })
    }
  }
</script>

<div class="login-page" tabindex="-1" {@attach enter}>
  {@render children()}
</div>

<style>
  .login-page {
    width: 100%;
    min-width: 0;
    outline: none;
  }
  :global([data-page-content]:has(> .login-page) > :not(.login-page)),
  .login-page:has(~ .login-page) {
    display: none !important;
  }
</style>
