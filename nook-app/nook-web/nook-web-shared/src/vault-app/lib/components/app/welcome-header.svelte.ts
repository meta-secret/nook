import { getContext, hasContext, setContext } from "svelte";
import type { Snippet } from "svelte";
import type { Attachment } from "svelte/attachments";
import { MediaQuery, SvelteSet } from "svelte/reactivity";

type ReturningTools = Snippet<[() => void]>;

/** One header owns the utility controls on the phone welcome and setup pages. */
export class WelcomeHeader {
  private readonly phone = new MediaQuery("(width < 40rem)");
  private readonly returning = new SvelteSet<HTMLElement>();
  private readonly pages = new SvelteSet<HTMLElement>();

  utilities = $state.raw<Snippet | false>(false);

  returningTools = $state.raw<ReturningTools | false>(false);
  returningToolsOpen = $state(false);
  /** A returning page consumes this once the requested control is ready. */
  returningAction = $state("");
  newKeyringMenuEpoch: number | false = false;

  showReturningTools(content: ReturningTools): Attachment<HTMLElement> {
    return () => {
      this.returningTools = content;
      return () => {
        if (this.returningTools !== content) return;
        this.returningTools = false;
        this.closeReturningTools();
      };
    };
  }

  openReturningTools(): void {
    if (this.returningTools) this.returningToolsOpen = true;
  }

  closeReturningTools(): void {
    this.returningToolsOpen = false;
    this.returningAction = "";
  }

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
    return (
      this.returning.size > 0 || (this.pages.size > 0 && this.phone.current)
    );
  }

  /** The returning workspace already selected its compact breakpoint. */
  readonly attachReturning: Attachment<HTMLElement> = (element) => {
    this.returning.add(element);
    return () => {
      this.returning.delete(element);
    };
  };

  readonly attach: Attachment<HTMLElement> = (element) => {
    this.pages.add(element);
    return () => {
      this.pages.delete(element);
    };
  };
}
