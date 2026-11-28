type TabId = string;
type Engine = "lite" | "cef";
type Control =
  | { state: "agent" }
  | { state: "awaiting_human"; reason: string }
  | { state: "human" };
interface Tab { id: TabId; owner: string; engine: Engine; control: Control; url?: string }
interface AxNode { node_ref: number; role: string; name?: string; children?: AxNode[] }

declare const tandem: {
  /** Open a tab in your workspace. Defaults to the light engine. */
  openTab(options?: { engine?: Engine }): TabId;
  /** Your tabs. Act on one only while `control.state` is "agent". */
  listTabs(): Tab[];
  /** Load an absolute URL and wait for it. */
  navigate(tab: TabId, url: string): void;
  /** The page's accessibility tree. Take a fresh one after the page changes. */
  snapshot(tab: TabId): { root: AxNode };
  /** Nodes in a snapshot or subtree that match every given field, in document
   *  order, without their children. `name` matches a case-insensitive substring. */
  find(tree: { root: AxNode } | AxNode, query: { role?: string; name?: string }): AxNode[];
  /** Click a node. Moves to a visible Chromium tab and retries if the light engine
   *  cannot. Returns the engine that clicked. */
  click(tab: TabId, nodeRef: number): Engine;
  /** Type into a field. Escalates like `click`. */
  typeText(tab: TabId, nodeRef: number, text: string): Engine;
  /** Ask the human to step in, for a login, CAPTCHA or 2FA. The tab pauses. */
  requestHuman(tab: TabId, reason: string): void;
  /** Take control back after `requestHuman`. */
  handBack(tab: TabId): void;
  /** Move a tab to a visible Chromium tab. The page reloads. */
  escalate(tab: TabId): Engine;
};
