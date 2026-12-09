<!-- What the browser extension does, inside its own setup item: autologin
     leads, told as the three moments of a sign-in, and the other powers
     follow as quieter rows. Everything here needs the extension. -->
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
    {
      title: I18N_KEYS.IdentityProtectionExtensionSaveTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionSaveDetail,
      icon: Save,
    },
    {
      title: I18N_KEYS.IdentityProtectionExtensionGenerateTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionGenerateDetail,
      icon: Dices,
    },
    {
      title: I18N_KEYS.IdentityProtectionExtensionPasskeyTitle,
      detail: I18N_KEYS.IdentityProtectionExtensionPasskeyDetail,
      icon: KeyRound,
    },
  ]
</script>

<ul class="powers" aria-label={vault.t(I18N_KEYS.IdentityProtectionExtensionPowers)}>
  <li class="power autologin" data-testid="extension-autologin">
    <LogIn class="power-icon size-4" aria-hidden="true" />
    <div class="power-copy">
      <span class="power-title">{vault.t(I18N_KEYS.IdentityProtectionExtensionAutologinTitle)}</span>
      <ol class="moments" aria-label={vault.t(I18N_KEYS.IdentityProtectionExtensionAutologinTitle)}>
        {#each moments as moment, index (moment)}
          <li>
            {#if index}<ArrowRight class="moment-arrow size-3" aria-hidden="true" />{/if}
            <span class="moment-number" aria-hidden="true">0{index + 1}</span>
            {vault.t(moment)}
          </li>
        {/each}
      </ol>
    </div>
  </li>
  {#each powers as power (power.title)}
    <li class="power">
      <power.icon class="power-icon size-4" aria-hidden="true" />
      <div class="power-copy">
        <span class="power-title">{vault.t(power.title)}</span>
        <span class="power-detail">{vault.t(power.detail)}</span>
      </div>
    </li>
  {/each}
</ul>

<style>
  .powers {
    display: grid;
    margin-top: 0.75rem;
  }
  .power {
    display: grid;
    grid-template-columns: 1rem minmax(0, 1fr);
    align-items: start;
    gap: 0.75rem;
    padding-block: 0.625rem;
    overflow-wrap: break-word;
  }
  .power + .power {
    border-top: 1px solid var(--border);
  }
  .power :global(.power-icon) {
    margin-top: 0.125rem;
    color: var(--muted-foreground);
  }
  .power-copy {
    display: grid;
    gap: 0.125rem;
    min-width: 0;
  }
  .power-title {
    color: var(--foreground);
    font-size: 0.8125rem;
    font-weight: 600;
  }
  .power-detail {
    color: var(--muted-foreground);
    font-size: 0.75rem;
    line-height: 1.45;
  }
  /* Autologin is why most people install the extension: it leads in a
     framed row with the titanium edge, told as the sign-in itself. */
  .autologin {
    padding: 0.75rem 0.875rem;
    border: 1px solid var(--border);
    border-inline-start: 2px solid var(--primary);
    background: var(--muted);
  }
  .autologin :global(.power-icon) {
    color: var(--primary);
  }
  .autologin .power-title {
    font-size: 0.875rem;
  }
  .moments {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.375rem 0.5rem;
    margin-top: 0.25rem;
    color: var(--foreground);
    font-size: 0.8125rem;
  }
  .moments li {
    display: inline-flex;
    align-items: baseline;
    gap: 0.375rem;
  }
  .moments :global(.moment-arrow) {
    align-self: center;
    color: var(--muted-foreground);
  }
  .moment-number {
    color: var(--muted-foreground);
    font: 0.6875rem/1 var(--font-mono);
    letter-spacing: 0.04em;
  }
</style>
