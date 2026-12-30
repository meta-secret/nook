import {
  configured_vault_translate_key_with_replacements,
  type NookAppLocale,
} from "$app-wasm";
import {
  TranslationMessage,
  type CatalogTranslationRequest,
} from "$lib/vault/translation";

/** The archive and startup guidance both render before the vault app mounts. */
export class ReleaseMessages {
  constructor(private readonly locale: NookAppLocale) {}

  translate = (request: CatalogTranslationRequest): string => {
    const message = new TranslationMessage(request);
    const replacements = message.translationReplacements();
    return configured_vault_translate_key_with_replacements(
      this.locale,
      message.translationKey(),
      Object.keys(replacements),
      Object.values(replacements),
    );
  };
}
