type TabId = string;
type Ref = string;
type Engine = "cef";
type Control =
  | { state: "agent" }
  | { state: "awaiting_human"; reason: string }
  | { state: "human" };
interface Tab {
  id: TabId; owner: string; engine: Engine; control: Control; url?: string;
  /** The tab whose page opened this one, such as a popup's. */
  opener?: TabId;
  /** The human's tab, taken with `takeTab`. Give it back with `releaseTab`. */
  taken?: boolean;
}
interface HumanTab { id: TabId; url: string; title: string; active: boolean }
interface SnapshotNode {
  /** `url` is a link's absolute URL. */
  ref?: Ref; role: string; name?: string; states?: string[]; value?: string; url?: string;
  children?: SnapshotNode[];
}
/** `nodes` holds every node, long lists in full, for code to filter. `text` is the
 *  compact outline the snapshot tool shows: long lists cut short, at most `max_bytes`,
 *  and `truncated` when cut. A row's name is its cells joined by " | ". */
interface Snapshot { nodes: SnapshotNode[]; text: string; truncated: boolean }
interface SnapshotOptions { mode?: "interactive" | "full"; ref?: Ref; query?: string; max_bytes?: number }
/** What every action returns. `snapshot` holds only what changed. */
interface ActionResult {
  engine: Engine; url: string | null; title: string; new_tabs?: TabId[];
  downloads?: { id: string; name: string }[]; snapshot?: { text: string }; note?: string;
  /** A dialog left open. Answer it with `handleDialog` before anything else. */
  dialog?: { kind: "alert" | "confirm" | "prompt" | "beforeunload"; message: string; default_text?: string };
}
type Modifier = "alt" | "control" | "meta" | "shift";

declare const tandem: {
  /** Open a tab in your workspace. */
  openTab(): TabId;
  /** Your tabs. Act on one only while `control.state` is "agent". */
  listTabs(): Tab[];
  /** Load a URL, or go `{ to: "back" | "forward" | "reload" }`, and wait. A path that
   *  starts with `/`, `./`, `../` or `?` is relative to the tab's page. */
  navigate(tab: TabId, target: string | { to: "back" | "forward" | "reload" }): ActionResult;
  /** Read the page. Nodes you can act on carry a `ref`. */
  snapshot(tab: TabId, options?: SnapshotOptions): Snapshot;
  /** Nodes in a snapshot or subtree that match every given field, in document order,
   *  with their children, so a row's buttons are in `row.children`. `name` matches a
   *  case-insensitive substring. Runs in the sandbox, with no call to the page. */
  find(tree: Snapshot | SnapshotNode, query: { role?: string; name?: string }): SnapshotNode[];
  /** The one node with this role and name, read fresh from the page. `name` matches
   *  exactly, ignoring case, or else as the one name that contains it. `near` is text
   *  of a row, group, form or dialog around it, or of the heading before it. Throws
   *  when none or several match, listing what is there. Use it, not refs, in scripts
   *  you may save as a recipe. */
  locate(tab: TabId, locator: { role?: string; name?: string; near?: string }): SnapshotNode & { ref: Ref; line: string };
  /** Click a node by its `ref`, or at `{ x, y }` in viewport CSS pixels. Throws
   *  `obscured` if something covers the node. */
  click(
    tab: TabId, target: Ref | { x: number; y: number },
    options?: { button?: "left" | "middle" | "right"; count?: number; modifiers?: Modifier[] },
  ): ActionResult;
  /** Move the pointer over a node, to open hover menus. */
  hover(tab: TabId, ref: Ref): ActionResult;
  /** Drag the node `from` and drop it on the node `to`. */
  drag(tab: TabId, from: Ref, to: Ref): ActionResult;
  /** Scroll the page, or the box holding `ref`. `pages` is 1 by default, at most 20.
   *  `to: "percent"` jumps straight to `percent` (0 to 100) of the way down, in one
   *  step: use it to find a row in a long or virtual list. For a list, pass the ref of
   *  the list or grid itself: a virtual list replaces its rows as it scrolls. `note`
   *  says where it ended, as a percentage. */
  scroll(
    tab: TabId,
    options: {
      to: "down" | "up" | "top" | "bottom" | "into_view" | "percent";
      ref?: Ref; pages?: number; percent?: number;
    },
  ): ActionResult;
  /** Type into a field by its `ref`. Replaces its text unless `mode` is "append". */
  typeText(
    tab: TabId, ref: Ref, text: string,
    options?: { mode?: "replace" | "append"; submit?: boolean },
  ): ActionResult;
  /** Press a key or chord, such as "Enter", "Escape", "ArrowDown" or "Control+a", on the
   *  focused node or on `ref`. */
  pressKey(tab: TabId, key: string, options?: { ref?: Ref }): ActionResult;
  /** Fill many fields at once. Text for textboxes, true or false for checkboxes, true to
   *  pick a radio, the option for selects and comboboxes, a number for sliders. */
  fillForm(tab: TabId, fields: { ref: Ref; value: string | boolean | number }[]): ActionResult;
  /** Choose options in a select, combobox, listbox or radio group, by value or label. */
  selectOption(tab: TabId, ref: Ref, values: string | string[]): ActionResult;
  /** Choose files for a file input. Paths are absolute, in an allowed folder. */
  uploadFile(tab: TabId, ref: Ref, paths: string | string[]): ActionResult;
  /** Ask the human to step in, for a login, CAPTCHA or 2FA. The tab pauses. */
  requestHuman(tab: TabId, reason: string): void;
  /** Take control back after `requestHuman`. */
  handBack(tab: TabId): void;
  /** Wait until `text` shows, `gone` goes, or the node `ref` goes. With `ref` and
   *  text, looks only inside that node. `timeout_ms` is 5000 by default, at most 10000. */
  waitFor(
    tab: TabId,
    condition: { text?: string; gone?: string; ref?: Ref; timeout_ms?: number },
  ): ActionResult;
  /** Close one of your tabs, such as a popup you are done with. */
  closeTab(tab: TabId): void;
  /** The human's own tabs that no agent holds. `active` is the one they are looking at. */
  listHumanTabs(): HumanTab[];
  /** Take one of the human's tabs. Drive it like your own. Their click takes it back. */
  takeTab(tab: TabId): void;
  /** Give a tab you took back to the human. It is never closed. */
  releaseTab(tab: TabId): void;
  /** A download's text, up to 64 KB. Its ID comes in an action's `downloads`. */
  readDownload(id: string): { text: string; bytes: number; truncated: boolean };
  /** Answer the open dialog: OK or leave when `accept`, else Cancel or stay. `text` fills a prompt. */
  handleDialog(tab: TabId, accept: boolean, text?: string): ActionResult;
  /** A small JPEG of the viewport, the full page or one node, as base64. */
  screenshot(
    tab: TabId, options?: { ref?: Ref; full_page?: boolean },
  ): { mime: string; base64: string; width: number; height: number; hint: string; cut?: string };
};
