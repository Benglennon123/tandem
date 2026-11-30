type TabId = string;
type Ref = string;
/** A row's name is its cells joined by " | ". In a grid its children are those cells. */
interface Node {
  ref?: Ref; role: string; name?: string; states?: string[]; value?: string; url?: string;
  children?: Node[];
}
/** What actions return. `snapshot.text` is only what changed. */
interface Result {
  url: string | null; title: string; new_tabs?: TabId[]; note?: string;
  downloads?: { id: string; name: string }[]; snapshot?: { text: string };
  /** Answer it with handleDialog first. */
  dialog?: { kind: string; message: string };
}

declare const tandem: {
  openTab(): TabId;
  /** Act on a tab only while its state is "agent". */
  listTabs(): { id: TabId; url?: string; opener?: TabId; control: { state: "agent" | "human" | "awaiting_human" } }[];
  /** `to` may be relative to the page. */
  navigate(tab: TabId, to: string | { to: "back" | "forward" | "reload" }): Result;
  /** `text` is a compact outline. Nodes you can act on have a `ref`. `query` filters,
   *  page text included. `ref` reads a subtree. */
  snapshot(tab: TabId, o?: { mode?: "interactive" | "full"; query?: string; ref?: Ref }): { nodes: Node[]; text: string; truncated: boolean };
  /** Matches, with children. `name` is a case-insensitive substring. */
  find(tree: { nodes: Node[] } | Node, q: { role?: string; name?: string }): Node[];
  /** One node, read fresh. `near` is text around it, such as its row. Throws unless
   *  exactly one matches. */
  locate(tab: TabId, q: { role?: string; name?: string; near?: string }): Node & { ref: Ref };
  /** By ref, or at viewport CSS pixels. Throws if something covers it. */
  click(tab: TabId, at: Ref | { x: number; y: number }, o?: { button?: "left" | "middle" | "right"; count?: number; modifiers?: ("alt" | "control" | "meta" | "shift")[] }): Result;
  hover(tab: TabId, ref: Ref): Result;
  drag(tab: TabId, from: Ref, to: Ref): Result;
  /** The page, or the box `ref`. `percent` is 0 to 100. `note` says where it ended. */
  scroll(tab: TabId, o: { to: "down" | "up" | "top" | "bottom" | "into_view" | "percent"; ref?: Ref; pages?: number; percent?: number }): Result;
  /** Replaces the text unless `mode` is "append". */
  typeText(tab: TabId, ref: Ref, text: string, o?: { mode?: "replace" | "append"; submit?: boolean }): Result;
  /** Such as "Enter" or "Control+a", on the focused node or `ref`. */
  pressKey(tab: TabId, key: string, o?: { ref?: Ref }): Result;
  /** Text, a checkbox's true or false, true for a radio, an option, a slider number. */
  fillForm(tab: TabId, fields: { ref: Ref; value: string | boolean | number }[]): Result;
  /** By value or label. A menu takes a path. */
  selectOption(tab: TabId, ref: Ref, values: string | string[]): Result;
  /** Absolute paths in an allowed folder. */
  uploadFile(tab: TabId, ref: Ref, paths: string | string[]): Result;
  /** Until `text` shows, `gone` goes or `ref` goes. 5 s default, 10 s max. */
  waitFor(tab: TabId, c: { text?: string; gone?: string; ref?: Ref; timeout_ms?: number }): Result;
  /** OK or leave when `accept`. `text` fills a prompt. */
  handleDialog(tab: TabId, accept: boolean, text?: string): Result;
  /** Pause for the human, for a login, CAPTCHA or 2FA. */
  requestHuman(tab: TabId, reason: string): void;
  handBack(tab: TabId): void;
  closeTab(tab: TabId): void;
  /** The human's free tabs. takeTab drives one until they click in it. */
  listHumanTabs(): { id: TabId; url: string; title: string; active: boolean }[];
  takeTab(tab: TabId): void;
  releaseTab(tab: TabId): void;
  /** A download's text, up to 64 KB. */
  readDownload(id: string): { text: string; truncated: boolean };
  /** Base64 you cannot see. Look with the screenshot tool. */
  screenshot(tab: TabId, o?: { ref?: Ref; full_page?: boolean }): { base64: string };
  /** Runs fn(...args) or an expression in the page. fn sees only args. For bulk reads. */
  evaluate(tab: TabId, fn: string | Function, ...args: any[]): any;
};
