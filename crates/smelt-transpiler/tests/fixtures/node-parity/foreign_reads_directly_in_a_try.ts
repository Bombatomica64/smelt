// A value its declared type does not hold, read in a statement of the `try` itself: no
// call is between the read and the handler. Arithmetic converts such a value as Node does;
// a place for a number (here a parameter) refuses it.
const marks = new Map<string, number>([["one", 1]]);
(marks as any).set("odd", "x");
const caught = (name: string, error: unknown): void => console.log(name, "caught", error instanceof TypeError);
const plain = (value: number): string => `${value}`;

try {
  console.log("sum", marks.get("odd")! + 1);
} catch (error) {
  caught("sum", error);
}
try {
  console.log("parameter", plain(marks.get("odd")!));
} catch (error) {
  caught("parameter", error);
}
try {
  const held = marks.get("odd");
  console.log("variable", typeof held);
} catch (error) {
  caught("variable", error);
}
try {
  console.log("fallback", (marks.get("odd") ?? 0) + 1);
} catch (error) {
  caught("fallback", error);
}
try {
  console.log("chain", marks.get("odd")?.toFixed(1));
} catch (error) {
  caught("chain", error);
}
try {
  marks.set("odd", (marks.get("odd") ?? 0) + 1);
  console.log("compound", marks.size);
} catch (error) {
  caught("compound", error);
}
try {
  if (marks.get("odd")! > 1) console.log("branch", "over");
  else console.log("branch", "under");
} catch (error) {
  caught("branch", error);
}
try {
  console.log("another entry", marks.get("one")! + 1, marks.get("none"));
} catch (error) {
  caught("another entry", error);
}

// A walk does not stop at it.
try {
  let count = 0;
  for (const value of marks.values()) count += typeof value === "number" ? 1 : 1;
  for (const [key] of marks.entries()) count += key.length;
  marks.forEach((_, key) => {
    count += key.length;
  });
  const [[first], [second]] = [...marks];
  console.log("walks", count, [...marks.values()].length, first, second);
} catch (error) {
  caught("walks", error);
}

// Through a map of another type, whose entries are records and lists.
interface Dog {
  name: string;
}
const dogs = new Map<string, Dog>([["a", { name: "Ada" }]]);
const things: Map<string, unknown> = dogs;
things.set("k", 7);
try {
  console.log("record", dogs.get("k")!.name);
} catch (error) {
  caught("record", error);
}
try {
  const { name } = dogs.get("k")!;
  console.log("record's part", name);
} catch (error) {
  caught("record's part", error);
}
const lists = new Map<string, number[]>([["a", [1]]]);
(lists as any).set("k", 7);
try {
  for (const item of lists.get("k")!) console.log("list", item);
} catch (error) {
  caught("list", error);
}

// In a `finally`, a nested `try`, a handler, a loop and a method.
try {
  try {
    console.log("first");
  } finally {
    console.log("finally", plain(marks.get("odd")!));
  }
} catch (error) {
  caught("finally", error);
}
try {
  try {
    console.log("nested", plain(marks.get("odd")!));
  } finally {
    console.log("inner");
  }
} catch (error) {
  caught("nested", error);
}
try {
  try {
    throw new Error("first");
  } catch {
    console.log("handler", plain(marks.get("odd")!));
  }
} catch (error) {
  caught("handler", error);
}
for (const key of ["one", "odd", "one"]) {
  try {
    console.log("loop", key, plain(marks.get(key)!));
  } catch (error) {
    caught("loop", error);
  }
}
class Board {
  marks = new Map<string, number>([["one", 1]]);
  others?: Map<string, number> = this.marks;
  read(key: string): number {
    try {
      return this.marks.get(key)! + 1;
    } catch {
      return -1;
    }
  }
}
const board = new Board();
(board.marks as any).set("odd", "x");
console.log("method", board.read("one"), board.read("odd"));
try {
  console.log("optional map", board.others?.get("odd"));
} catch (error) {
  caught("optional map", error);
}

// Behind a cast.
const parsed: unknown = JSON.parse('{"items": ["x"], "size": "y"}');
try {
  console.log("item", (parsed as { items: number[] }).items[0]! * 2);
} catch (error) {
  caught("item", error);
}
try {
  console.log("property", (parsed as { size: number }).size * 2);
} catch (error) {
  caught("property", error);
}
try {
  const { size } = parsed as { size: number };
  console.log("destructured", size * 2);
} catch (error) {
  caught("destructured", error);
}
console.log("end");
