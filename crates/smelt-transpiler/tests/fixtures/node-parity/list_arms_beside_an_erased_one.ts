// A list slot of several list arms whose elements have no name in common.
type Query = { source: "m"; text: string } | { source: "l"; compute: { by: string } };
type Shared = { style?: string } & ({ format: "t"; queries: Query[] } | { q: string }) & Record<string, unknown>;
interface Column { name: string; hide?: boolean }
type Board = { viz: "t"; requests: Shared[] } | { viz: "c"; requests: Column[] } | { viz: "o"; requests: unknown[] };
function count(board: Board): string {
  return `${board.viz} ${board.requests.length} ${JSON.stringify(board.requests)}`;
}
console.log(count({ viz: "t", requests: [
  { format: "t", queries: [{ source: "m", text: "a" }, { source: "l", compute: { by: "avg" } }] },
  { format: "t", queries: [{ source: "m", text: "d" }] },
] }));
console.log(count({ viz: "c", requests: [{ name: "x" }, { name: "y", hide: true }] }));
function first(rows: Shared[] | Column[] | unknown[]): number { return rows.length; }
console.log(first([{ name: "x" }]), first([{ q: "a" }, { q: "b" }]), first([[1], ["a"]]));
// An arm of the element that lacks the property says nothing of it either.
interface Plain { name: string; hide?: boolean }
interface Rows { format: "t"; queries: Query[]; limit: number }
type Panel = { viz: "a"; requests: Shared[] } | { viz: "b"; requests: Plain[] } | { viz: "c"; requests: Rows[] };
const panel = (shown: Panel): string => JSON.stringify(shown);
console.log(panel({ viz: "a", requests: [{ format: "t", queries: [{ source: "m", text: "e" }] }] }));
