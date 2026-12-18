import { getContext, hasContext, setContext } from "svelte";
import type { Snippet } from "svelte";
import type { Attachment } from "svelte/attachments";
import { MediaQuery, SvelteSet } from "svelte/reactivity";

/** One header owns the utility controls on the phone welcome and setup pages. */
export class WelcomeHeader {
  private readonly phone = new MediaQuery("(width < 40rem)");
  private readonly pages = new SvelteSet<HTMLElement>();

  utilities = $state.raw<Snippet | false>(false);

  showUtilities(content: Snippet): Attachment<HTMLElement> {
    return () => {
      this.utilities = content;
      return () => {
        if (this.utilities === content) this.utilities = false;
      };
    };
  }

  static install(): WelcomeHeader {
    return setContext(WelcomeHeader, new WelcomeHeader());
  }

  static current() {
    if (!hasContext(WelcomeHeader)) return;
    return getContext<WelcomeHeader>(WelcomeHeader);
  }

  get compact(): boolean {
    return this.pages.size > 0 && this.phone.current;
  }

  readonly attach: Attachment<HTMLElement> = (element) => {
    this.pages.add(element);
    return () => {
      this.pages.delete(element);
    };
  };
}
