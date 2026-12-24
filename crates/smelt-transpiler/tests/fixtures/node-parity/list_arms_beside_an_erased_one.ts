// A list slot of several list arms whose elements have no name in common.
type Query = { source: "m"; text: string } | { source: "l"; compute: { by: string } };
type Shared = { style?: string } & ({ format: "t"; queries: Query[] } | { q: string });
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
