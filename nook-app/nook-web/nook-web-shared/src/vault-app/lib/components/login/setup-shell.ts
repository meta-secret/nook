/** A step's place among its stage's steps, both counted from 1. */
export type SetupMeterPosition = {
  readonly current: number;
  readonly total: number;
};

/** Whether a setup step shows how far through its stage it is. */
export enum SetupMeterKind {
  /** The step stands alone, such as a choice between ways to continue. */
  Hidden = "hidden",
  Shown = "shown",
}

export type SetupMeter =
  | { readonly kind: SetupMeterKind.Hidden }
  | {
      readonly kind: SetupMeterKind.Shown;
      readonly position: SetupMeterPosition;
    };

export const NO_SETUP_METER: SetupMeter = { kind: SetupMeterKind.Hidden };

export function setupMeter(position: SetupMeterPosition): SetupMeter {
  return { kind: SetupMeterKind.Shown, position };
}
