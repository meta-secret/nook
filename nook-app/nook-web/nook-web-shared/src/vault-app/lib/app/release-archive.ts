import type { NookAppLocale } from "$app-wasm";
import { Effect } from "effect";

/** Archive-capable deployments publish the picker alongside its JSON index. */
class SimpleReleaseArchive {
  readonly href = "/releases/";

  localizedHref(locale: NookAppLocale): string {
    return locale === "ru" ? this.href + "ru.html" : this.href;
  }

  async available(): Promise<boolean> {
    const options: RequestInit = {
      method: "HEAD",
      mode: "same-origin",
      redirect: "error",
      credentials: "same-origin",
      cache: "no-cache",
      referrerPolicy: "no-referrer",
    };
    const probe = Effect.tryPromise(() =>
      fetch("/releases/index.json", options),
    );
    const result = await Effect.runPromise(Effect.result(probe));
    if (result._tag === "Failure") return false;
    const response = result.success;
    const mime = response.headers.get("content-type")?.split(";")[0];
    return (
      response.status === 200 &&
      mime?.trim().toLowerCase() === "application/json"
    );
  }
}
export const simpleReleaseArchive = new SimpleReleaseArchive();
