type TabId = string;
type Engine = "cef";
type Control =
  | { state: "agent" }
  | { state: "awaiting_human"; reason: string }
  | { state: "human" };
interface Tab { id: TabId; owner: string; engine: Engine; control: Control; url?: string }
interface AxNode { node_ref: number; role: string; name?: string; children?: AxNode[] }

declare const tandem: {
  /** Open a tab in your workspace. */
  openTab(): TabId;
  /** Your tabs. Act on one only while `control.state` is "agent". */
  listTabs(): Tab[];
  /** Load an absolute URL and wait for it. */
  navigate(tab: TabId, url: string): void;
  /** The page's accessibility tree. Take a fresh one after the page changes. */
  snapshot(tab: TabId): { root: AxNode };
  /** Nodes in a snapshot or subtree that match every given field, in document
   *  order, without their children. `name` matches a case-insensitive substring. */
  find(tree: { root: AxNode } | AxNode, query: { role?: string; name?: string }): AxNode[];
  /** Click a node, by its `node_ref` from a snapshot. */
  click(tab: TabId, nodeRef: number): void;
  /** Type into a field, by its `node_ref` from a snapshot. */
  typeText(tab: TabId, nodeRef: number, text: string): void;
  /** Ask the human to step in, for a login, CAPTCHA or 2FA. The tab pauses. */
  requestHuman(tab: TabId, reason: string): void;
  /** Take control back after `requestHuman`. */
  handBack(tab: TabId): void;
};
