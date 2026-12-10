<script lang="ts">
  import type { SecretOperationResult } from "$lib/vault/secret-operation-failure";
  import type { SecretMutationOutcome } from "$lib/vault/secrets";
  import type { NookSecretListItem } from "$lib/nook";
  import { VaultEditDecision } from "$app-wasm";
  import type { VaultEditRestriction, VaultState } from "$lib/vault.svelte";
  import SecretDetail from "./vault/SecretDetail.svelte";
  import {
    SecretItemView,
    SecretRowGlyphKind,
    type SecretItemViewSubject,
  } from "./vault/secret-item-view";
  import type { SecretFieldCopy } from "./vault/secret-detail-copies";
  import {
    AuthenticatorCodePresentationKind,
    ClipboardNoticeKind,
    PasskeyDetailsPresentationKind,
    SecretHistoryPresentationKind,
    SecretRevealKind,
    SecretPageInteractionKind,
    type AuthenticatorCodePresentation,
    type ClipboardNotice,
    type PasskeyDetailsPresentation,
    type SecretHistoryPresentation,
    type SecretReveal,
  } from "./secret-vault-state";

  let {
    item,
    row,
    first = false,
    expanded,
    pageInteraction,
    reveal = { kind: SecretRevealKind.Hidden },
    authenticatorCode = { kind: AuthenticatorCodePresentationKind.Hidden },
    passkeyDetails = { kind: PasskeyDetailsPresentationKind.Hidden },
    secretHistory = { kind: SecretHistoryPresentationKind.Hidden },
    copiedNotice = { kind: ClipboardNoticeKind.Hidden },
    onToggleExpand,
    onToggleReveal,
    onEditItem,
    onDeleteSecret,
    onCopyToClipboard,
    onCopySecret,
    vault,
    editRestriction = { decision: VaultEditDecision.Allowed },
  }: {
    item: NookSecretListItem;
    /** Grid row of this entry in the two-pane vault list. */
    row: number;
    /** First entry of the list: draws the list's top edge. */
    first?: boolean;
    expanded: boolean;
    pageInteraction: SecretPageInteractionKind;
    reveal?: SecretReveal;
    authenticatorCode?: AuthenticatorCodePresentation;
    passkeyDetails?: PasskeyDetailsPresentation;
    secretHistory?: SecretHistoryPresentation;
    copiedNotice?: ClipboardNotice;
    onToggleExpand: (id: string) => void;
    onToggleReveal: (id: string) => Promise<void>;
    onEditItem: (item: NookSecretListItem) => Promise<void>;
    onDeleteSecret: (
      id: string,
    ) => Promise<SecretOperationResult<SecretMutationOutcome.Deleted>>;
    onCopyToClipboard: (args: SecretFieldCopy) => Promise<void>;
    onCopySecret: (id: string) => Promise<void>;
    vault: VaultState;
    editRestriction?: VaultEditRestriction;
  } = $props();

  const view = $derived.by(() => {
    const subject: SecretItemViewSubject = { item, vault };
    return new SecretItemView(subject);
  });
  const glyph = $derived(view.glyph);
</script>

<div class="contents" data-testid="vault-group-{item.typeName}">
  <div class="contents" data-testid="secret-row">
    <button
      type="button"
      class="nk-vault-item"
      style:grid-row={String(row)}
      data-edge={first ? "first" : "inner"}
      aria-expanded={expanded}
      data-testid="secret-row-toggle"
      onclick={() => onToggleExpand(item.id)}
    >
      {#if glyph.kind === SecretRowGlyphKind.Monogram}
        <span
          class="nk-tile nk-tile-sm nk-monogram"
          aria-hidden="true"
          data-testid="secret-row-monogram">{glyph.letter}</span
        >
      {:else}
        <span class="nk-tile nk-tile-sm"><glyph.icon class="size-4" /></span>
      {/if}
      <span class="min-w-0">
        <span
          class="block truncate text-[0.9375rem] font-medium text-foreground"
          data-testid="secret-row-heading">{view.title}</span
        >
        {#if view.facts.length > 0}
          <span class="nk-row-facts" data-testid="secret-row-facts">
            {#each view.facts as fact (fact.field)}
              {@const FactIcon = SecretItemView.factIcon(fact.field)}
              {@const factLabel = vault.t(view.factLabelKey(fact.field))}
              <span
                class="nk-row-fact"
                title={factLabel}
                data-testid="secret-row-fact-{fact.field}"
                ><FactIcon class="size-3" aria-hidden="true" /><span
                  class="sr-only">{factLabel}:</span
                ><span class="truncate" data-testid="secret-row-fact-text"
                  >{fact.text}</span
                ></span
              >
            {/each}
          </span>
        {/if}
      </span>
      <span class="nk-tag nk-row-type" data-testid="secret-row-type"
        >{vault.t(view.typeLabelKey)}</span
      >
    </button>
    {#if expanded}
      <SecretDetail
        {item}
        {pageInteraction}
        {reveal}
        {authenticatorCode}
        {passkeyDetails}
        {secretHistory}
        {copiedNotice}
        {editRestriction}
        {onToggleReveal}
        {onEditItem}
        {onDeleteSecret}
        {onCopyToClipboard}
        {onCopySecret}
        {vault}
      />
    {/if}
  </div>
</div>
