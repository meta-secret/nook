/** Reads a transient import field once and clears it when its element is removed. */
export class ImportInput {
  private input: HTMLInputElement | false = false;

  readonly attach = (input: HTMLInputElement) => {
    this.input = input;
    return () => {
      input.value = "";
      this.input = false;
    };
  };

  take(): string {
    if (!this.input) return "";
    const value = this.input.value;
    this.clear();
    return value;
  }

  clear(): void {
    if (this.input) this.input.value = "";
  }

  focus(): void {
    if (this.input) this.input.focus();
  }
}
