import type { Component } from "svelte";
import {
  Braces,
  CalendarClock,
  CreditCard,
  FileText,
  HardDrive,
  Hash,
  Info,
  LifeBuoy,
  Link,
  Globe,
  IdCard,
  KeyRound,
  Landmark,
  Building2,
  MapPin,
  Paperclip,
  ShieldCheck,
  Sprout,
  StickyNote,
  UserRound,
} from "@lucide/svelte";
import { I18N_KEYS } from "../../../../generated/i18n-keys";
import type { NookSecretListItem } from "$lib/nook";
import { SecretType } from "$lib/nook";
import type { VaultState } from "$lib/vault.svelte";
import { formatFileSize } from "./file-size";

export type SecretItemViewSubject = {
  readonly item: NookSecretListItem;
  readonly vault: VaultState;
};

const MASK = "••••";

/** What a fact on the second line of a list row is about. */
export enum SecretRowFactField {
  Username = "username",
  Website = "website",
  CardNumber = "card-number",
  Expiry = "expiry",
  Cardholder = "cardholder",
  Account = "account",
  RecoveryCodes = "recovery-codes",
  FileName = "file-name",
  FileSize = "file-size",
  Summary = "summary",
}

export type SecretRowFact = {
  readonly field: SecretRowFactField;
  readonly text: string;
};

/** What the leading tile of a list row shows. */
export enum SecretRowGlyphKind {
  /** The first letter of the site, so logins read apart at a glance. */
  Monogram = "monogram",
  /** The glyph of the secret type. */
  Icon = "icon",
}

export type SecretRowGlyph =
  | { readonly kind: SecretRowGlyphKind.Monogram; readonly letter: string }
  | { readonly kind: SecretRowGlyphKind.Icon; readonly icon: Component };

/** The glyph and label that name a secret type wherever it is shown. */
export class SecretTypePresentation {
  static icon(type: SecretType): Component {
    switch (type) {
      case SecretType.Login:
        return Globe;
      case SecretType.ApiKey:
        return Braces;
      case SecretType.SeedPhrase:
        return Sprout;
      case SecretType.Authenticator:
        return ShieldCheck;
      case SecretType.Passkey:
        return KeyRound;
      case SecretType.CreditCard:
        return CreditCard;
      case SecretType.FileAttachment:
        return Paperclip;
      case SecretType.SecureNote:
        return StickyNote;
      case SecretType.Person:
        return UserRound;
      case SecretType.Address:
        return MapPin;
      case SecretType.IdentityDocument:
        return IdCard;
      case SecretType.InternationalAccount:
        return Landmark;
      case SecretType.DomesticAccount:
        return Building2;
    }
  }

  static labelKey(type: SecretType): string {
    switch (type) {
      case SecretType.Login:
        return I18N_KEYS.VaultTypesLogin;
      case SecretType.ApiKey:
        return I18N_KEYS.VaultTypesApiKey;
      case SecretType.SeedPhrase:
        return I18N_KEYS.VaultTypesSeedPhrase;
      case SecretType.Authenticator:
        return I18N_KEYS.VaultTypesAuthenticator;
      case SecretType.Passkey:
        return I18N_KEYS.VaultTypesPasskey;
      case SecretType.CreditCard:
        return I18N_KEYS.VaultTypesCreditCard;
      case SecretType.FileAttachment:
        return I18N_KEYS.VaultTypesFileAttachment;
      case SecretType.SecureNote:
        return I18N_KEYS.VaultTypesSecureNote;
      case SecretType.Person:
        return I18N_KEYS.VaultTypesPerson;
      case SecretType.Address:
        return I18N_KEYS.VaultTypesAddress;
      case SecretType.IdentityDocument:
        return I18N_KEYS.VaultTypesIdentityDocument;
      case SecretType.InternationalAccount:
        return I18N_KEYS.VaultTypesInternationalAccount;
      case SecretType.DomesticAccount:
        return I18N_KEYS.VaultTypesDomesticAccount;
    }
  }
}

/** Titles, subtitles and the type glyph for one secret in the vault list. */
export class SecretItemView {
  constructor(private readonly subject: SecretItemViewSubject) {}

  private t(key: string): string {
    return this.subject.vault.t(key);
  }

  get icon(): Component {
    return SecretTypePresentation.icon(this.subject.item.type);
  }

  get typeLabelKey(): string {
    return SecretTypePresentation.labelKey(this.subject.item.type);
  }

  /** Short description used when the item has no better title. */
  get summary(): string {
    const { item, vault } = this.subject;
    switch (item.type) {
      case SecretType.Login:
        return (
          item.username.trim() ||
          item.websiteUrl.trim() ||
          this.t(I18N_KEYS.VaultTypesLogin)
        );
      case SecretType.ApiKey:
        return item.websiteUrl.trim() || this.t(I18N_KEYS.VaultTypesApiKey);
      case SecretType.SeedPhrase: {
        const label =
          item.name.trim() || this.t(I18N_KEYS.VaultFieldsUnnamedSeedPhrase);
        const words = item.seedWordCount;
        if (words !== 12 && words !== 24) return label;
        const wordsArgs: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.VaultFieldsSeedPhraseSummary,
          replacements: { label, count: String(words) },
        };
        return vault.t(wordsArgs);
      }
      case SecretType.Authenticator:
        return item.account.trim() || item.issuer.trim();
      case SecretType.Passkey:
        return (
          item.passkeyUserDisplayName.trim() ||
          item.passkeyUserName.trim() ||
          item.rpId.trim() ||
          this.t(I18N_KEYS.VaultTypesPasskey)
        );
      case SecretType.CreditCard: {
        const last4 = item.last4.trim();
        if (last4) return `${MASK} ${last4}`;
        return item.title.trim() || this.t(I18N_KEYS.VaultFieldsUnnamedCard);
      }
      case SecretType.FileAttachment:
        return (
          item.fileName.trim() ||
          item.title.trim() ||
          this.t(I18N_KEYS.VaultFieldsNoTitle)
        );
      case SecretType.SecureNote:
        return item.title.trim() || this.t(I18N_KEYS.VaultFieldsNoTitle);
      case SecretType.Person:
      case SecretType.Address:
      case SecretType.IdentityDocument:
      case SecretType.InternationalAccount:
      case SecretType.DomesticAccount:
        return (
          item.summary.trim() ||
          item.displayTitle.trim() ||
          this.t(I18N_KEYS.VaultFieldsUnnamedPersonalData)
        );
    }
  }

  get title(): string {
    const { item } = this.subject;
    switch (item.type) {
      case SecretType.Login:
        return item.websiteHost || this.t(I18N_KEYS.VaultFieldsNoWebsite);
      case SecretType.CreditCard:
        return (
          item.title.trim() ||
          this.summary ||
          this.t(I18N_KEYS.VaultFieldsUnnamedCard)
        );
      case SecretType.FileAttachment:
        return (
          item.title.trim() ||
          item.fileName.trim() ||
          this.t(I18N_KEYS.VaultFieldsNoTitle)
        );
      case SecretType.Authenticator:
        return item.issuer.trim() || this.summary;
      case SecretType.Passkey:
        return item.rpId.trim() || this.summary;
      case SecretType.ApiKey:
      case SecretType.SeedPhrase:
      case SecretType.SecureNote:
        return this.summary;
      case SecretType.Person:
      case SecretType.Address:
      case SecretType.IdentityDocument:
      case SecretType.InternationalAccount:
      case SecretType.DomesticAccount:
        return item.displayTitle.trim() || this.summary;
    }
  }

  /** Leading tile: a site monogram for logins, the type glyph otherwise. */
  get glyph(): SecretRowGlyph {
    const { item } = this.subject;
    const letter =
      item.type === SecretType.Login
        ? item.websiteHost.trim().charAt(0).toUpperCase()
        : "";
    if (letter) return { kind: SecretRowGlyphKind.Monogram, letter };
    return { kind: SecretRowGlyphKind.Icon, icon: this.icon };
  }

  /** Second line in the list: labeled facts that tell this item apart. */
  get facts(): readonly SecretRowFact[] {
    return this.factCandidates().filter((fact) => fact.text);
  }

  private factCandidates(): readonly SecretRowFact[] {
    const { item, vault } = this.subject;
    switch (item.type) {
      case SecretType.Login:
        return [
          { field: SecretRowFactField.Username, text: item.username.trim() },
          {
            field: SecretRowFactField.Website,
            text: this.websiteDetail(),
          },
        ];
      case SecretType.CreditCard:
        return [
          {
            field: SecretRowFactField.CardNumber,
            text:
              item.title.trim() && item.last4.trim()
                ? `${MASK} ${item.last4.trim()}`
                : "",
          },
          { field: SecretRowFactField.Expiry, text: this.cardExpiration() },
          {
            field: SecretRowFactField.Cardholder,
            text: item.cardholderName.trim(),
          },
        ];
      case SecretType.Authenticator: {
        const codesArgs: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.VaultFieldsRowRecoveryCodes,
          replacements: { count: String(item.backupCodeCount) },
        };
        return [
          {
            field: SecretRowFactField.Account,
            text: item.issuer.trim() ? item.account.trim() : "",
          },
          {
            field: SecretRowFactField.RecoveryCodes,
            text: item.backupCodeCount > 0 ? vault.t(codesArgs) : "",
          },
        ];
      }
      case SecretType.Passkey:
        return [
          {
            field: SecretRowFactField.Account,
            text: item.rpId.trim() ? this.summary : "",
          },
        ];
      case SecretType.ApiKey: {
        const expiresAt = item.expiresAt.trim();
        const expiresArgs: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.VaultFieldsRowExpires,
          replacements: { date: expiresAt },
        };
        return [
          {
            field: SecretRowFactField.Expiry,
            text: expiresAt ? vault.t(expiresArgs) : "",
          },
        ];
      }
      case SecretType.FileAttachment:
        return [
          {
            field: SecretRowFactField.FileName,
            text:
              item.title.trim() && item.fileName.trim() !== item.title.trim()
                ? item.fileName.trim()
                : "",
          },
          {
            field: SecretRowFactField.FileSize,
            text: item.sizeBytes > 0 ? formatFileSize(item.sizeBytes) : "",
          },
        ];
      case SecretType.SeedPhrase:
      case SecretType.SecureNote:
        return [];
      case SecretType.Person:
      case SecretType.Address:
      case SecretType.IdentityDocument:
      case SecretType.InternationalAccount:
      case SecretType.DomesticAccount:
        return [
          { field: SecretRowFactField.Summary, text: this.distinctSummary() },
        ];
    }
  }

  /** Glyph that labels a fact on the second line of a row. */
  static factIcon(field: SecretRowFactField): Component {
    switch (field) {
      case SecretRowFactField.Username:
      case SecretRowFactField.Account:
      case SecretRowFactField.Cardholder:
        return UserRound;
      case SecretRowFactField.Website:
        return Link;
      case SecretRowFactField.CardNumber:
        return Hash;
      case SecretRowFactField.Expiry:
        return CalendarClock;
      case SecretRowFactField.RecoveryCodes:
        return LifeBuoy;
      case SecretRowFactField.FileName:
        return FileText;
      case SecretRowFactField.FileSize:
        return HardDrive;
      case SecretRowFactField.Summary:
        return Info;
    }
  }

  /** Name of a fact for assistive technology and the hover hint. */
  factLabelKey(field: SecretRowFactField): string {
    switch (field) {
      case SecretRowFactField.Username:
        return I18N_KEYS.VaultFieldsUsername;
      case SecretRowFactField.Website:
        return I18N_KEYS.VaultFieldsWebsiteLabel;
      case SecretRowFactField.CardNumber:
        return I18N_KEYS.VaultFieldsCardNumber;
      case SecretRowFactField.Expiry:
        return I18N_KEYS.VaultFieldsExpiration;
      case SecretRowFactField.Cardholder:
        return I18N_KEYS.VaultFieldsCardholderName;
      case SecretRowFactField.Account:
        return I18N_KEYS.VaultFieldsAccount;
      case SecretRowFactField.RecoveryCodes:
        return I18N_KEYS.VaultFieldsBackupCodes;
      case SecretRowFactField.FileName:
        return I18N_KEYS.VaultFieldsFileName;
      case SecretRowFactField.FileSize:
        return I18N_KEYS.VaultFieldsFileSize;
      case SecretRowFactField.Summary:
        return this.typeLabelKey;
    }
  }

  /** The login's address when it says more than the host in the heading:
   * a path, or another subdomain. */
  private websiteDetail(): string {
    const { item } = this.subject;
    const host = item.websiteHost.trim();
    const url = SecretItemView.bareUrl(item.websiteUrl);
    if (!host) return "";
    switch (url.toLowerCase()) {
      case host:
      case `www.${host}`:
        return "";
      default:
        return url;
    }
  }

  /** A website as people read it: without the scheme or a closing slash. */
  private static bareUrl(url: string): string {
    return url
      .trim()
      .replace(/^[a-z][a-z\d+.-]*:\/\//i, "")
      .replace(/\/$/, "");
  }

  /** Card expiry as MM/YY, or whichever half is known. */
  private cardExpiration(): string {
    const { item } = this.subject;
    const month = item.expirationMonth.trim();
    const year = item.expirationYear.trim();
    if (month && year) return `${month.padStart(2, "0")}/${year.slice(-2)}`;
    return month || year;
  }

  /** The Rust summary when it adds something the title does not already say. */
  private distinctSummary(): string {
    const summary = this.subject.item.summary.trim();
    switch (summary) {
      case this.title:
        return "";
      default:
        return summary;
    }
  }
}
