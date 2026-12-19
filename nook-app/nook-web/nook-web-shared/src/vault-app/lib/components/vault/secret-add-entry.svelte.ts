/**
 * The page header's Add: a one-shot request the secret list answers by
 * opening its type picker. The list takes each request once, so a list
 * remounted afterwards does not open the picker again.
 */
export class SecretAddEntry {
  private requested = $state(false);

  private typePickerRequested = $state(false);

  /** The phone page's Back replaces the editor's inner Back. */
  requestTypePicker(): void {
    this.typePickerRequested = true;
  }

  takeTypePicker(): boolean {
    if (!this.typePickerRequested) return false;
    this.typePickerRequested = false;
    return true;
  }

  request(): void {
    this.requested = true;
  }

  /** Whether a request is waiting; taking it clears it. */
  take(): boolean {
    if (!this.requested) return false;
    this.requested = false;
    return true;
  }
}
