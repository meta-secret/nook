/** Scalar ABI of the Rust pre-engine runtime compiled by nook-i18n-codegen. */
export const BrowserLocale: {
  readonly English: "en";
  readonly Russian: "ru";
};
export type BrowserLocale = (typeof BrowserLocale)[keyof typeof BrowserLocale];
export const browserLocales: readonly ["en", "ru"];

type PreEngineHost = {
  input_len(index: number): number;
  read_unit(index: number, offset: number): number;
  append_range(index: number, start: number, end: number): void;
};

export type PreEngineImports = { readonly host: PreEngineHost };

export type PreEngineInstance = {
  landing_locale(count: number): 0 | 1;
  startup_locale(count: number): 0 | 1;
  interpolate(count: number): void;
};

export function instantiate(imports: PreEngineImports): PreEngineInstance;
