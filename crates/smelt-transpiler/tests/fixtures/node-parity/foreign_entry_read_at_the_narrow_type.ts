// An entry its declared type does not hold, written through a wider view.
function attempt(name: string, run: () => string): void {
  try {
    console.log(name, run());
  } catch (error) {
    console.log(name, error instanceof TypeError);
  }
}
const narrow = new Map<string, number>([["one", 1]]);
const wide: Map<string, unknown> = narrow;
wide.set("name", "x");
wide.set("none", undefined);
attempt("the wide view", () => `${wide.get("name")} ${wide.size}`);
attempt("another entry", () => `${narrow.get("one")} ${narrow.size} ${narrow.has("name")}`);
attempt("undefined", () => `${narrow.get("none")}`);
attempt("the entry", () => `${narrow.get("name")}`);
narrow.set("name", 5);
attempt("written over", () => `${narrow.get("name")} ${wide.get("name")}`);

const members = new Set<number>([1]);
const seen: Set<unknown> = members;
seen.add("x");
attempt("the members", () => `${[...members].join()}`);
attempt("the wide members", () => `${[...seen].join()}`);
attempt("a typed walk", () => {
  let read = "";
  for (const member of members) {
    read += `${member} `;
  }
  return read;
});
interface Cell<V> {
  items: V[];
}
const cell: Cell<number> = { items: [1] };
const open: Cell<unknown> = cell;
open.items.push("x");
attempt("a list item", () => `${cell.items.join()} ${open.items.join()}`);
