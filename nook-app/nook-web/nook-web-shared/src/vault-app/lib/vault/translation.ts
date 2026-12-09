import type { I18nKey } from "../../../generated/i18n-keys";

export type TranslationRequest<Key extends string = string> =
  | Key
  | {
      readonly key: Key;
      readonly replacements: Readonly<Record<string, string>>;
    };

/** A statically known message from the built-in application catalog. */
export type CatalogTranslationRequest = TranslationRequest<I18nKey>;

export class TranslationMessage {
  constructor(private readonly value: TranslationRequest) {}
  translationKey(): string {
    const request = this.value;
    return typeof request === "string" ? request : request.key;
  }

  translationReplacements(): Readonly<Record<string, string>> {
    const request = this.value;
    return typeof request === "string" ? {} : request.replacements;
  }
}
