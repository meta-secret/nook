<script lang="ts">
  import { ArrowLeft, ChevronRight } from "@lucide/svelte";
  import { tick } from "svelte";
  import { I18N_KEYS } from "../../../generated/i18n-keys";
  import { FormControlFocus } from "./ui/form-control-focus.svelte";
  import { Button } from "$lib/components/ui/button";
  import type { SecretOperationResult } from "$lib/vault/secret-operation-failure";
  import type { SecretMutationOutcome } from "$lib/vault/secrets";
  import type { NookSecretListItem } from "$lib/nook";
  import { VaultEditDecision } from "$app-wasm";
  import type { VaultEditRestriction, VaultState } from "$lib/vault.svelte";
  import SecretDetail from "./vault/SecretDetail.svelte";
  import {
    SecretItemView,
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
  const TypeIcon = $derived(view.icon);
  const trigger = new FormControlFocus<HTMLButtonElement>();
  const focusOptions: FocusOptions = { preventScroll: true };
  const backScroll: ScrollIntoViewOptions = { block: "start" };
  const rowScroll: ScrollIntoViewOptions = {
    block: "nearest",
    inline: "nearest",
  };

  // The phone document and the framed workspace scroll independently.
  let pageTop = 0;
  let listTop = 0;

  function openRow() {
    pageTop = document.documentElement.scrollTop;
    const shell = trigger.ref?.closest(".shell-scroll");
    if (shell) listTop = shell.scrollTop;
    onToggleExpand(item.id);
  }

  function focusBack(button: HTMLButtonElement) {
    if (button.getClientRects().length === 0) return;
    button.focus(focusOptions);
    button.scrollIntoView(backScroll);
  }

  async function returnToList() {
    onToggleExpand(item.id);
    await tick();
    const button = trigger.ref;
    if (!button) return;
    const shell = button.closest(".shell-scroll");
    if (shell) shell.scrollTop = listTop;
    document.documentElement.scrollTop = pageTop;
    button.focus(focusOptions);
    // Keep the restored offsets when the row fits. Otherwise reveal it in
    // both scroll containers, including its margin for the sticky bars.
    if (button.getClientRects().length) {
      button.scrollIntoView(rowScroll);
    }
  }
</script>

<div class="contents" data-testid="vault-group-{item.typeName}">
  <div class="contents" data-testid="secret-row">
    <Button
      variant="plain"
      type="button"
      {@attach trigger.attach}
      class="nk-vault-item"
      style="grid-row: {row}"
      data-edge={first ? "first" : "inner"}
      aria-expanded={expanded}
      data-testid="secret-row-toggle"
      onclick={openRow}
    >
      <!-- The type's glyph, framed as in the new-secret picker. -->
      <span
        class="nk-row-glyph"
        title={vault.t(view.typeLabelKey)}
        data-testid="secret-row-icon"
        ><TypeIcon class="size-5" aria-hidden="true" /><span class="sr-only"
          >{vault.t(view.typeLabelKey)}</span
        ></span
      >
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
      <ChevronRight class="nk-row-chevron size-4" aria-hidden="true" />
    </Button>
    {#if expanded}
      <Button
        type="button"
        variant="ghost"
        class="nk-detail-back min-h-11 scroll-mt-28 self-start @min-[56rem]/vault:hidden"
        data-testid="secret-detail-back"
        {@attach focusBack}
        onclick={() => void returnToList()}
      >
        <ArrowLeft aria-hidden="true" />
        <span>{vault.t(I18N_KEYS.CommonBack)}</span>
      </Button>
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
