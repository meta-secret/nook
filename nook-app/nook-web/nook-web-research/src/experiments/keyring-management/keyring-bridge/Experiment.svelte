<script lang="ts">
  import { Fingerprint, Vault } from '@lucide/svelte'
  import ExperimentBack from '$lib/components/ExperimentBack.svelte'
  import type { ExperimentProps } from '../../index'
  import {
    keyrings,
    vaults,
    keyringVaultFixtures,
  } from '../_shared/keyring-vault-fixtures'
  import BridgeGraph from './BridgeGraph.svelte'
  import { BridgePerspective } from './bridge-perspective'

  let { navigate }: ExperimentProps = $props()

  let selectedPerspective = $state(BridgePerspective.Keyrings)
  let selectedKeyringId = $state('idn_7c9d')
  let selectedVaultId = $state('vlt_home')
  const selectedKeyring = $derived(
    keyringVaultFixtures.keyringById(selectedKeyringId),
  )
  const selectedVault = $derived(
    keyringVaultFixtures.vaultById(selectedVaultId),
  )
  const selectedVaultGrants = $derived(
    keyringVaultFixtures.grantsForVault(selectedVaultId),
  )
</script>

<svelte:head>
  <title>Identity bridge · Nook research</title>
</svelte:head>

<main class="min-h-svh bg-[#08090a] text-[#f4f3f0]">
  <ExperimentBack {navigate} />

  <nav
    class="keyring-menu"
    aria-label={selectedPerspective === BridgePerspective.Keyrings
      ? 'Identities'
      : 'Vaults'}
  >
    <p class="perspective-heading">Browse by</p>
    <div class="perspective-switch" aria-label="Browse by">
      <button
        type="button"
        class:active={selectedPerspective === BridgePerspective.Keyrings}
        aria-pressed={selectedPerspective === BridgePerspective.Keyrings}
        onclick={() => (selectedPerspective = BridgePerspective.Keyrings)}
      >
        <Fingerprint class="size-4" />
        <span>Identity</span>
      </button>
      <button
        type="button"
        class:active={selectedPerspective === BridgePerspective.Vaults}
        aria-pressed={selectedPerspective === BridgePerspective.Vaults}
        onclick={() => (selectedPerspective = BridgePerspective.Vaults)}
      >
        <Vault class="size-4" />
        <span>Vault</span>
      </button>
    </div>

    {#if selectedPerspective === BridgePerspective.Keyrings}
      <ol>
        {#each keyrings as keyring (keyring.id)}
          {@const active = keyring.id === selectedKeyringId}
          {@const vaultCount = keyringVaultFixtures.grantsForKeyring(
            keyring.id,
          ).length}
          <li>
            <button
              type="button"
              class:active
              aria-label={`${keyring.label}, ${keyring.description}, ${vaultCount} ${vaultCount === 1 ? 'vault' : 'vaults'}`}
              aria-current={active ? 'page' : 'false'}
              onclick={() => (selectedKeyringId = keyring.id)}
            >
              <span class="keyring-mark"><Fingerprint class="size-4" /></span>
              <span class="keyring-copy">
                <strong>{keyring.label}</strong>
                <small>{keyring.description}</small>
              </span>
              <span class="keyring-count"
                ><Vault class="size-3" /> {vaultCount}</span
              >
            </button>
          </li>
        {/each}
      </ol>
    {:else}
      <ol class="vault-list">
        {#each vaults as vault (vault.id)}
          {@const active = vault.id === selectedVaultId}
          {@const keyringCount = keyringVaultFixtures.grantsForVault(
            vault.id,
          ).length}
          <li>
            <button
              type="button"
              class:active
              aria-label={`${vault.label}, ${vault.description}, ${keyringCount} ${keyringCount === 1 ? 'identity' : 'identities'}`}
              aria-current={active ? 'page' : 'false'}
              onclick={() => (selectedVaultId = vault.id)}
            >
              <span class="keyring-mark"><Vault class="size-4" /></span>
              <span class="keyring-copy">
                <strong>{vault.label}</strong>
                <small>{vault.description}</small>
              </span>
              <span class="keyring-count"
                ><Fingerprint class="size-3" /> {keyringCount}</span
              >
            </button>
          </li>
        {/each}
      </ol>
    {/if}
  </nav>

  <section class="page" aria-labelledby="bridge-title">
    {#if selectedPerspective === BridgePerspective.Keyrings}
      <header class="page-header">
        <p class="eyebrow">Identity view</p>
        <h1 id="bridge-title">
          {selectedKeyring.label} connects its devices to {keyringVaultFixtures.grantsForKeyring(
            selectedKeyringId,
          ).length}
          {keyringVaultFixtures.grantsForKeyring(selectedKeyringId).length === 1
            ? 'vault'
            : 'vaults'}.
        </h1>
        <p class="lede">
          Device keys establish where this distributed identity can act. Vault
          grants define what it may open.
        </p>
      </header>
    {:else}
      <header class="page-header">
        <p class="eyebrow">Vault view</p>
        <h1 id="bridge-title">
          {selectedVaultGrants.length}
          {selectedVaultGrants.length === 1 ? 'identity' : 'identities'} can open
          {selectedVault.label}.
        </h1>
        <p class="lede">
          The vault grant names who may open it. Each identity carries evidence
          of the devices where it can act.
        </p>
      </header>
    {/if}

    <div class="graph-shell">
      {#key `${selectedPerspective}:${selectedKeyringId}:${selectedVaultId}`}
        <BridgeGraph
          perspective={selectedPerspective}
          keyringId={selectedKeyringId}
          vaultId={selectedVaultId}
        />
      {/key}
    </div>
  </section>
</main>

<style>
  .keyring-menu {
    position: fixed;
    top: 50%;
    left: 1.5rem;
    z-index: 30;
    width: 18rem;
    min-height: 28.25rem;
    transform: translateY(-50%);
  }

  .perspective-heading,
  .eyebrow {
    font-family:
      ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    text-transform: uppercase;
    letter-spacing: 0.18em;
  }

  .perspective-heading {
    margin: 0 0 0.55rem 0.75rem;
    color: #92928e;
    font-size: 0.5625rem;
  }

  .perspective-switch {
    display: grid;
    width: calc(100% - 0.75rem);
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.35rem;
    margin: 0 0 1.85rem 0.75rem;
  }

  .perspective-switch button {
    position: relative;
    display: flex;
    min-height: 3rem;
    align-items: center;
    gap: 0.5rem;
    padding: 0.55rem 0.75rem 0.55rem 1rem;
    border: 0;
    background: transparent;
    color: #5f605d;
    font-family:
      ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    font-size: 0.6875rem;
    letter-spacing: 0.08em;
    text-align: left;
    text-transform: uppercase;
  }

  .perspective-switch button::before,
  .keyring-menu ol button::before {
    position: absolute;
    top: 50%;
    left: 0;
    width: 1px;
    background: #3f403e;
    content: '';
    transform: translateY(-50%);
  }

  .perspective-switch button::before {
    height: 1.25rem;
  }
  .perspective-switch button.active {
    background: linear-gradient(90deg, #17181a 0%, transparent 100%);
    color: #f4f3f0;
  }
  .perspective-switch button.active::before {
    height: 2rem;
    background: #ff6b3d;
  }
  .perspective-switch button:focus-visible,
  .keyring-menu ol button:focus-visible {
    outline: 0;
    box-shadow: inset 0 -1px #8b8b88;
  }

  .keyring-menu ol {
    display: grid;
    gap: 0.55rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .keyring-menu ol button {
    position: relative;
    display: grid;
    width: 100%;
    min-height: 4.6rem;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.8rem;
    padding: 0.6rem 0.9rem;
    border: 0;
    border-radius: 2.5rem 0 0 2.5rem;
    background: transparent;
    color: #92928e;
    text-align: left;
  }

  .keyring-menu ol button::before {
    left: -0.75rem;
    height: 1.5rem;
    background: #4a4a48;
  }
  .keyring-menu ol button.active {
    background: linear-gradient(90deg, #1b1c1e 0%, transparent 100%);
    color: #f4f3f0;
  }
  .keyring-menu ol button.active::before {
    height: 3.5rem;
    background: #ff6b3d;
  }

  .keyring-mark {
    display: grid;
    width: 2.75rem;
    height: 2.75rem;
    place-items: center;
    border: 1px solid #3a3b3d;
    border-radius: 999px;
  }

  .keyring-menu ol button.active .keyring-mark {
    border-color: #c9c8c4;
  }
  .keyring-copy {
    min-width: 0;
  }
  .keyring-copy strong,
  .keyring-copy small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .keyring-copy strong {
    color: inherit;
    font-size: 0.875rem;
    font-weight: 500;
  }
  .keyring-copy small {
    margin-top: 0.2rem;
    color: #92928e;
    font-size: 0.6875rem;
  }
  .keyring-count {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    color: #92928e;
    font-family: ui-monospace, monospace;
    font-size: 0.625rem;
  }

  .page {
    min-height: 100svh;
    padding: 4.5rem 3.5rem 2.5rem 21.75rem;
  }

  .page-header,
  .graph-shell {
    max-width: 82rem;
    margin-right: auto;
  }
  .eyebrow {
    margin: 0;
    color: #ff6b3d;
    font-size: 0.625rem;
  }
  h1 {
    max-width: 66rem;
    margin: 0.75rem 0 0;
    font-size: clamp(2.35rem, 4vw, 3.75rem);
    line-height: 1.02;
    font-weight: 500;
    letter-spacing: -0.045em;
  }
  .lede {
    max-width: 46rem;
    margin: 0.8rem 0 0;
    color: #777774;
    font-size: 0.8125rem;
    line-height: 1.55;
  }
  .graph-shell {
    margin-top: 1.7rem;
  }

  @media (width < 70rem) {
    .page {
      padding-right: 2rem;
    }
  }

  @media (width < 48rem) {
    .keyring-menu {
      position: relative;
      top: auto;
      left: auto;
      width: auto;
      min-height: 0;
      padding: 5.5rem 1.25rem 0;
      transform: none;
    }
    .perspective-heading {
      margin-left: 0;
    }
    .perspective-switch {
      width: 100%;
      margin: 0 0 1.35rem;
    }
    .perspective-switch button {
      min-height: 2.75rem;
      justify-content: center;
      padding: 0.5rem 0.75rem;
    }
    .keyring-menu ol,
    .keyring-menu ol.vault-list {
      display: grid;
      gap: 0.45rem;
      padding: 0;
    }
    .keyring-menu li {
      width: 100%;
    }
    .keyring-menu ol button {
      min-height: 3.75rem;
      grid-template-columns: auto minmax(0, 1fr) auto;
      justify-items: initial;
      gap: 0.7rem;
      padding: 0.55rem 0.8rem;
      border-radius: 2.25rem 0 0 2.25rem;
    }
    .keyring-menu ol button::before {
      top: 50%;
      bottom: auto;
      left: 0;
      width: 1px;
      height: 1.5rem;
      transform: translateY(-50%);
    }
    .keyring-menu ol button.active::before {
      width: 1px;
      height: 3rem;
    }
    .keyring-mark {
      width: 2.375rem;
      height: 2.375rem;
    }
    .keyring-copy {
      width: auto;
      text-align: left;
    }
    .keyring-copy strong {
      font-size: 0.8125rem;
    }
    .keyring-copy small {
      display: block;
    }
    .keyring-count {
      display: flex;
    }
    .page {
      min-height: auto;
      padding: 2rem 0 4rem;
    }
    .page-header {
      padding: 0 1.25rem;
    }
    h1 {
      max-width: 22rem;
      font-size: clamp(2.25rem, 10.5vw, 2.75rem);
      line-height: 1.04;
    }
    .lede {
      max-width: 22rem;
    }
    .graph-shell {
      margin-top: 1.4rem;
    }
  }
</style>
