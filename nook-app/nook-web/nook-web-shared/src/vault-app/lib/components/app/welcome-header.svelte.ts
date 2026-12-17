import { getContext, setContext } from "svelte";
import type { Attachment } from "svelte/attachments";
import { MediaQuery } from "svelte/reactivity";

/** One header owns the utility controls while the phone welcome is mounted. */
export class WelcomeHeader {
  private readonly phone = new MediaQuery("(width < 40rem)");
  private welcome = $state.raw<HTMLElement>();

  static install(): WelcomeHeader {
    return setContext(WelcomeHeader, new WelcomeHeader());
  }

  static current(): WelcomeHeader | undefined {
    return getContext<WelcomeHeader | undefined>(WelcomeHeader);
  }

  get compact(): boolean {
    return !!this.welcome && this.phone.current;
  }

  readonly attach: Attachment<HTMLElement> = (element) => {
    this.welcome = element;
    return () => {
      if (this.welcome === element) this.welcome = undefined;
    };
  };
}
