/** More `tandem` methods. The human pins comments to elements of their pages, such as
 *  "this button overflows". Pick one up, fix it in the code, then resolve it. */
interface TandemComments {
  /** Open comments, or every one with state "all". `site` is a host or origin. */
  comments(o?: { site?: string; state?: "open" | "all" }): { id: string; page: string; text: string; element: string; state: string; by?: string; reply?: string }[];
  /** Puts you on its page, in the human's tab if one shows it, and marks it taken.
   *  `ref` is the element, or null when it is not on the page now. `screenshot` is
   *  a PNG path, `context` an outline around the element. */
  openComment(id: string): { tab: TabId; ref: Ref | null; text: string; url: string; element: string; context: string; viewport?: string; screenshot?: string; note?: string };
  /** Marks it done. `reply` is one or two short sentences the human reads. */
  resolveComment(id: string, reply: string): null;
  /** Leaves your own comment on an element of your tab's page, for the human. */
  addComment(at: At, text: string): { id: string };
}
