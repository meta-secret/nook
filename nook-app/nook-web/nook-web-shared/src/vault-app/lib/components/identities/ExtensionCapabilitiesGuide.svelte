<!-- What the browser extension does, inside its own setup item: autologin
     leads, told as the three moments of a sign-in, and the other powers
     follow on one quiet line. Everything here needs the extension. -->
<script lang="ts">
  import { ArrowRight, Dices, KeyRound, LogIn, Save } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const moments = [
    I18N_KEYS.IdentityProtectionExtensionVisitSite,
    I18N_KEYS.IdentityProtectionExtensionChooseSignIn,
    I18N_KEYS.IdentityProtectionExtensionSignedIn,
  ]
  const powers = [
    { title: I18N_KEYS.IdentityProtectionExtensionSaveTitle, icon: Save },
    { title: I18N_KEYS.IdentityProtectionExtensionGenerateTitle, icon: Dices },
    { title: I18N_KEYS.IdentityProtectionExtensionPasskeyTitle, icon: KeyRound },
  ]
</script>

<div class="powers">
  <div class="autologin" data-testid="extension-autologin">
    <LogIn class="power-icon size-4" aria-hidden="true" />
    <div class="power-copy">
      <span class="power-title">{vault.t(I18N_KEYS.IdentityProtectionExtensionAutologinTitle)}</span>
      <ol class="moments" aria-label={vault.t(I18N_KEYS.IdentityProtectionExtensionAutologinTitle)}>
        {#each moments as moment, index (moment)}
          <li>
            <span class="moment-head" aria-hidden="true">
              <span class="moment-number">0{index + 1}</span>
              {#if index < moments.length - 1}<span class="moment-rule"></span><ArrowRight class="moment-arrow size-3" />{/if}
            </span>
            <span class="moment-text">{vault.t(moment)}</span>
          </li>
        {/each}
      </ol>
    </div>
  </div>
  <ul class="also" aria-label={vault.t(I18N_KEYS.IdentityProtectionExtensionPowers)}>
    {#each powers as power (power.title)}
      <li><power.icon class="size-3.5 shrink-0" aria-hidden="true" />{vault.t(power.title)}</li>
    {/each}
  </ul>
</div>

<style>
  .powers {
    display: grid;
    gap: 0.625rem;
    margin-top: 0.75rem;
    container: powers / inline-size;
  }
  /* Autologin is why most people install the extension: it leads in a
     framed row with the titanium edge, told as the sign-in itself. */
  .autologin {
    display: grid;
    grid-template-columns: 1rem minmax(0, 1fr);
    align-items: start;
    gap: 0.75rem;
    padding: 0.75rem 0.875rem;
    border: 1px solid var(--border);
    border-inline-start: 2px solid var(--primary);
    background: var(--muted);
  }
  .autologin :global(.power-icon) {
    margin-top: 0.125rem;
    color: var(--primary);
  }
  .power-copy {
    display: grid;
    gap: 0.125rem;
    min-width: 0;
  }
  .power-title {
    color: var(--foreground);
    font-size: 0.875rem;
    font-weight: 600;
  }
  /* Three equal moments on one ruler: number, a rule to the next moment,
     then the moment itself under it. */
  .moments {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.75rem;
    margin-top: 0.375rem;
  }
  .moments li {
    display: grid;
    align-content: start;
    gap: 0.25rem;
    min-width: 0;
  }
  .moment-head {
    display: flex;
    align-items: center;
    /* The last moment has no arrow; keep its head as tall as the others. */
    min-height: 0.75rem;
    gap: 0.375rem;
    color: var(--muted-foreground);
  }
  .moment-number {
    font: 0.6875rem/1 var(--font-mono);
    letter-spacing: 0.04em;
  }
  .moment-rule {
    flex: 1;
    height: 1px;
    background: var(--border);
  }
  .moment-head :global(.moment-arrow) {
    flex: none;
    margin-inline-start: -0.5rem;
  }
  .moment-text {
    color: var(--foreground);
    font-size: 0.8125rem;
    line-height: 1.4;
  }
  /* The other powers: names only, on one line that wraps when narrow. */
  .also {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem 1.25rem;
    padding-inline-start: calc(0.875rem + 2px);
    color: var(--muted-foreground);
    font-size: 0.8125rem;
  }
  .also li {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
  }
  @container powers (width < 30rem) {
    .moments {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.5rem;
    }
    .moments li {
      grid-template-columns: 1.5rem minmax(0, 1fr);
      align-items: baseline;
    }
    .moment-rule,
    .moment-head :global(.moment-arrow) {
      display: none;
    }
  }
</style>
