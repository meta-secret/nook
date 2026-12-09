import {
  browserLocales,
  instantiate,
  type BrowserLocale,
  type PreEngineImports,
  type PreEngineInstance,
} from "./generated/pre-engine.js";

export type PreEngineLocaleRequest = {
  readonly stored: string;
  readonly languages: readonly string[];
};

type TemplateInputs = {
  readonly template: string;
  readonly values: Readonly<Record<string, string>>;
};

/** Synchronous host string access for the Rust pre-engine ABI. */
class PreEngineText {
  private inputs: readonly string[] = [];
  private output = "";
  private input(index: number): string {
    const text = this.inputs[index];
    if (typeof text !== "string")
      throw new RangeError("Unknown pre-engine input");
    return text;
  }

  private readonly rust: PreEngineInstance;

  constructor() {
    const imports: PreEngineImports = {
      host: {
        input_len: (index) => this.input(index).length,
        read_unit: (...[index, offset]) => this.input(index).charCodeAt(offset),
        append_range: (...[index, start, end]) => {
          this.output += this.input(index).slice(start, end);
        },
      },
    };
    this.rust = instantiate(imports);
  }

  landingLocale(request: PreEngineLocaleRequest): BrowserLocale {
    this.inputs = [request.stored, ...request.languages];
    return browserLocales[this.rust.landing_locale(this.inputs.length)];
  }

  startupLocale(request: PreEngineLocaleRequest): BrowserLocale {
    this.inputs = [request.stored, ...request.languages];
    return browserLocales[this.rust.startup_locale(this.inputs.length)];
  }

  format(request: TemplateInputs): string {
    this.inputs = [request.template, ...Object.entries(request.values).flat()];
    this.output = "";
    this.rust.interpolate(this.inputs.length);
    return this.output;
  }
}

export const preEngineText = new PreEngineText();
