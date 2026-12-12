import type { FormEventHandler } from "svelte/elements";

export { default as Input } from "./input.svelte";
export { InputOwnership } from "./input-ownership";

export type InputEditEvent = Parameters<FormEventHandler<HTMLInputElement>>[0];
