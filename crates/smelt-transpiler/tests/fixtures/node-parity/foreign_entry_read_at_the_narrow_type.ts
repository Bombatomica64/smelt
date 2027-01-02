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

// Of a text no record can be made: a walk passes over it, everything else has it.
interface Dog {
  name: string;
}
const dogs = new Map<string, Dog>([["a", { name: "Ada" }]]);
const things: Map<string, unknown> = dogs;
things.set("k", "free");
attempt("a record's size", () => `${dogs.size} ${dogs.has("k")} ${[...dogs.keys()].join()}`);
attempt("a record's entry", () => `${dogs.get("k")!.name}`);
attempt("a record's walk", () => [...dogs.values()].map((dog) => `${dog.name}`).join());
attempt("a walk of any value", () => {
  let read = "";
  dogs.forEach((value: unknown) => {
    read += `${typeof value} `;
  });
  return read;
});
attempt("a wide walk", () => [...things.values()].map((value) => typeof value).join());

// Whether a record is true is asked as whether there is one: of a `0` that is another question.
things.set("zero", 0);
attempt("a record's truth", () => (dogs.get("zero") ? "yes" : "no"));
attempt("or another", () => `${typeof (dogs.get("zero") || "none")}`);
attempt("another record's truth", () => (dogs.get("a") ? "yes" : "no"));
