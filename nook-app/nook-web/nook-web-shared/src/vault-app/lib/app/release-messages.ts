import {
  configured_vault_translate_key,
  configured_vault_translate_key_with_replacements,
  type NookAppLocale,
} from "$app-wasm";
import type { CatalogTranslationRequest } from "$lib/vault/translation";

/** The archive and startup guidance both render before the vault app mounts. */
export class ReleaseMessages {
  constructor(private readonly locale: NookAppLocale) {}

  translate = (request: CatalogTranslationRequest): string => {
    switch (typeof request) {
      case "string":
        return configured_vault_translate_key(this.locale, request);
      default:
        return configured_vault_translate_key_with_replacements(
          this.locale,
          request.key,
          Object.keys(request.replacements),
          Object.values(request.replacements),
        );
    }
  };
}
