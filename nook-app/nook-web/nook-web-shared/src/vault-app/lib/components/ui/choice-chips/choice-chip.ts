/** One chip of a choice group: the value it picks and the words it shows. */
export type ChoiceChip<Value extends string = string> = {
  readonly value: Value;
  readonly label: string;
};

export enum ChoiceLayout {
  Chips = "chips",
  Segmented = "segmented",
}
