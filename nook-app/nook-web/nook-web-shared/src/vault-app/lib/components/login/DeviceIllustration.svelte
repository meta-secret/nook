<script lang="ts">
  import { ArrowRight, KeyRound, Link2, LockKeyhole } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import VaultPictogram from './VaultPictogram.svelte'
  import { PictogramKind } from './pictogram-kind'
  import { SetupDetail } from './setup-detail'

  let {
    vault,
    detail,
  }: {
    vault: VaultState
    detail: SetupDetail.Device | SetupDetail.Others
  } = $props()
</script>

{#snippet arrow()}
  <span class="arrow"><ArrowRight size={20} aria-hidden="true" /></span>
{/snippet}

{#if detail === SetupDetail.Device}
  <div class="sequence">
    <span class="step">
      <span class="masked" aria-hidden="true">
        {#each [1, 2, 3, 4] as dot (dot)}
          <i></i>
        {/each}
      </span>
      {vault.t(I18N_KEYS.FirstRunGuideDetailPassword)}
    </span>
    {@render arrow()}
    <span class="step">
      <LockKeyhole size={28} aria-hidden="true" />
      {vault.t(I18N_KEYS.FirstRunGuideDetailEncrypt)}
    </span>
    {@render arrow()}
    <span class="step">
      <VaultPictogram kind={PictogramKind.Device} />
      {vault.t(I18N_KEYS.FirstRunGuideDetailVault)}
    </span>
  </div>
{:else}
  <div class="sequence other">
    <div class="alternatives">
      <span
        ><Link2 size={24} aria-hidden="true" />{vault.t(
          I18N_KEYS.FirstRunGuideDetailInvite,
        )}</span
      >
      <span class="or">{vault.t(I18N_KEYS.FirstRunOr)}</span>
      <span
        ><KeyRound size={24} aria-hidden="true" />{vault.t(
          I18N_KEYS.FirstRunGuideDetailRecovery,
        )}</span
      >
    </div>
    {@render arrow()}
    <span class="step">
      <span class="copies">
        <VaultPictogram kind={PictogramKind.Device} />
        <VaultPictogram kind={PictogramKind.Device} />
      </span>
      {vault.t(I18N_KEYS.FirstRunGuideDetailCopy)}
    </span>
  </div>
{/if}

<style>
  .sequence {
    --dot-pitch: 2px;
    display: grid;
    grid-template-columns: 1fr auto 1fr auto 1fr;
    gap: 0.5rem;
    text-align: center;
    text-wrap: balance;
    overflow-wrap: anywhere;
    line-height: 1.3;
  }
  .step {
    display: grid;
    grid-template-rows: 34px auto;
    justify-items: center;
    align-items: center;
    gap: 0.625rem;
    align-self: start;
    min-width: 0;
  }
  .masked,
  .copies {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .masked i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: currentColor;
  }
  .arrow {
    display: grid;
    height: 34px;
    place-items: center;
    color: var(--setup-quiet);
  }
  .other {
    grid-template-columns: 1.25fr auto 1fr;
    align-items: center;
  }
  .other .step {
    align-self: center;
  }
  .alternatives {
    justify-self: center;
    display: grid;
    gap: 4px;
  }
  .alternatives span {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .alternatives :global(svg) {
    flex: none;
  }
  .or {
    justify-self: center;
    color: var(--setup-quiet);
  }
  @media (max-width: 30rem) {
    .sequence:not(.other) {
      grid-template-columns: 1fr;
      gap: 4px;
      width: fit-content;
      margin-inline: auto;
    }
    .sequence:not(.other) .step {
      grid-template-columns: 48px auto;
      grid-template-rows: 34px;
      text-align: start;
    }
    .sequence:not(.other) .arrow {
      width: 48px;
      height: 18px;
      transform: rotate(90deg);
    }
    .alternatives span {
      flex-direction: column;
      gap: 4px;
    }
  }
</style>
