type TabId = string;
type Ref = string;
type Query = { role?: string; name?: string; near?: string };
/** A ref, or a query for the node `locate` would find. */
type At = Ref | Query;
/** A row's name is its cells joined by " | ", which in a grid are its children. */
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

/** Page methods take an optional tab first, by default your last. `navigate` opens one if you have none. */
declare const tandem: {
openTab(): TabId;
/** Act on a tab only while its state is "agent". */
listTabs(): { id: TabId; url?: string; opener?: TabId; control: { state: "agent" | "human" | "awaiting_human" } }[];
/** `to` may be relative. */
navigate(to: string | { to: "back" | "forward" | "reload" }): Result;
/** `text` is a compact outline. Nodes you can act on have a `ref`. `query` filters, page text included. `ref` reads a subtree. */
snapshot(o?: { mode?: "interactive" | "full"; query?: string; ref?: Ref }): { nodes: Node[]; text: string; truncated: boolean };
/** Matches, with children. `name` is a substring, any case. */
find(tree: { nodes: Node[] } | Node, q: { role?: string; name?: string }): Node[];
/** One node, read fresh. `near` is text around it, such as its row. Throws unless exactly one matches. */
locate(q: Query): Node & { ref: Ref };
/** By ref, or at viewport CSS pixels. Throws if covered. */
click(at: At | { x: number; y: number }, o?: { button?: "left" | "middle" | "right"; count?: number; modifiers?: ("alt" | "control" | "meta" | "shift")[] }): Result;
hover(at: At): Result;
drag(from: At, to: At): Result;
/** The page, or the box `ref`. `percent` is 0 to 100. `note` says where it ended. */
scroll(o: { to: "down" | "up" | "top" | "bottom" | "into_view" | "percent"; ref?: Ref; pages?: number; percent?: number }): Result;
/** Replaces the text unless `mode` is "append". */
typeText(at: At, text: string, o?: { mode?: "replace" | "append"; submit?: boolean }): Result;
/** Such as "Enter" or "Control+a", on the focused node or `ref`. */
pressKey(key: string, o?: { ref?: Ref }): Result;
/** By label or ref. Labels not shown go in `missing`, so one object fills each step. */
fillForm(fields: Record<string, string | boolean | number>): Result;
/** By value or label. A menu takes a path. */
selectOption(at: At, values: string | string[]): Result;
/** Absolute paths in an allowed folder. */
uploadFile(at: At, paths: string | string[]): Result;
/** Until `text` shows or `gone` or `ref` goes. 5 s default, 10 s max. */
waitFor(c: { text?: string; gone?: string; ref?: Ref; timeout_ms?: number }): Result;
/** OK or leave when `accept`. `text` fills a prompt. */
handleDialog(accept: boolean, text?: string): Result;
/** Pause for the human, for a login, CAPTCHA or 2FA. */
requestHuman(reason: string): void;
addSiteRule(text: string): void;
removeSiteRule(text: string): void;
handBack(): void;
closeTab(): void;
/** The human's free tabs. takeTab drives one until they click. */
listHumanTabs(): { id: TabId; url: string; title: string; active: boolean; left?: true }[];
takeTab(tab: TabId): void;
releaseTab(tab: TabId): void;
/** A download's text, up to 64 KB. */
readDownload(id: string): { text: string; truncated: boolean };
/** Base64 you cannot see. Look with the screenshot tool. */
screenshot(o?: { ref?: Ref; full_page?: boolean }): { base64: string };
logs(o?: { all?: boolean; since?: "load" | "last" }): { console: string[]; network: string[]; note?: string };
/** Runs fn(...args) or an expression in the page. fn sees only args. No async or fetch. */
evaluate(fn: string | Function, ...args: any[]): any;
};
