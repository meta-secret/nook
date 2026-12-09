import type { VaultState } from "$lib/vault.svelte";
import type { NookAppLocale } from "$app-wasm";
import {
  configured_vault_translation_catalog,
  resolve_preferred_app_locale,
} from "$app-wasm";
import { err, ok, type Result } from "neverthrow";
import { I18N_KEYS } from "../../../generated/i18n-keys";

export enum LocaleUpdateFailureKind {
  SavedLocaleReadFailed = "saved-locale-read-failed",
  CatalogReadFailed = "catalog-read-failed",
  PreferencePersistenceFailed = "preference-persistence-failed",
  DocumentLanguageUpdateFailed = "document-language-update-failed",
}

export class LocaleUpdateFailure {
  readonly translationKey = I18N_KEYS.ErrorsVaultGeneric;
  constructor(readonly kind: LocaleUpdateFailureKind) {}
}

export type LocaleUpdate = {
  readonly newLocale: NookAppLocale;
};

export enum LocaleUpdateOutcome {
  Updated = "updated",
}

/** Owns locale catalog preparation and persistence for one application state. */
export class VaultLocaleActions {
  constructor(private readonly state: VaultState) {}

  preferredLocale(): Result<NookAppLocale, LocaleUpdateFailure> {
    try {
      const saved = localStorage.getItem("nook_locale");
      const preference: Parameters<typeof resolve_preferred_app_locale>[0] = saved
        ? { kind: "saved", value: saved }
        : { kind: "missing" };
      return ok(
        resolve_preferred_app_locale(
          preference,
          this.state.browserLocale.language_tags(),
        ),
      );
    } catch {
      return err(
        new LocaleUpdateFailure(LocaleUpdateFailureKind.SavedLocaleReadFailed),
      );
    }
  }

  private catalog(request: LocaleUpdate): Result<string, LocaleUpdateFailure> {
    try {
      return ok(configured_vault_translation_catalog(request.newLocale));
    } catch {
      return err(
        new LocaleUpdateFailure(LocaleUpdateFailureKind.CatalogReadFailed),
      );
    }
  }

  async updateLocale(
    request: LocaleUpdate,
  ): Promise<Result<LocaleUpdateOutcome, LocaleUpdateFailure>> {
    const catalog = this.catalog(request);
    if (catalog.isErr()) return err(catalog.error);
    try {
      localStorage.setItem("nook_locale", request.newLocale);
    } catch {
      return err(
        new LocaleUpdateFailure(
          LocaleUpdateFailureKind.PreferencePersistenceFailed,
        ),
      );
    }
    try {
      if ("document" in globalThis)
        document.documentElement.lang = request.newLocale;
    } catch {
      return err(
        new LocaleUpdateFailure(
          LocaleUpdateFailureKind.DocumentLanguageUpdateFailed,
        ),
      );
    }
    this.state.locale = request.newLocale;
    this.state.translations = catalog.value;
    return ok(LocaleUpdateOutcome.Updated);
  }
}
