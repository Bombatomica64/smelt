const m = new Map<string | number, number | string>();
m.set("a", 1);
m.set(2, "b");
console.log(m.size, m.has("a"), m.has(2), m.has("zz"), m.get("a"), m.get(2));
console.log(m.delete("a"), m.delete(9), m.size);
const s = new Set<string | number>();
s.add("a");
s.add(2);
console.log(s.size, s.has("a"), s.has(2), s.delete("a"), s.delete(9), s.size);
const o = new Map<object, number>();
const k = { v: 1 };
o.set(k, 1);
console.log(o.size, o.has(k), o.get(k), o.delete(k), o.size);
const n = new Map<number | null, string>();
n.set(1, "x");
n.set(null, "y");
console.log(n.size, n.has(1), n.has(null), n.get(null), n.delete(1), n.size);

function look(m: Map<string | number, string>, key: string | number): void {
  console.log(m.has(key), m.get(key), m.delete(key), m.size);
}
look(new Map<string | number, string>([["a", "x"], [1, "y"]]), "a");
look(new Map<string | number, string>([["a", "x"], [1, "y"]]), 1);
look(new Map<string | number, string>([["a", "x"], [1, "y"]]), 7);


const flags = new Map<boolean | string, number>();
flags.set(true, 1);
flags.set("true", 2);
console.log(flags.size, flags.get(true), flags.get("true"), flags.delete(true), flags.size);

function filler(): () => string {
  const counts = new Map<string | number, number | string>();
  const seen = new Set<string | number>();
  return () => {
    try {
      counts.set("a", 1);
      counts.set(2, "b");
      counts.delete("a");
      seen.add("x");
      seen.add(counts.size);
      seen.delete("x");
    } finally {
      counts.set("runs", seen.size);
    }
    return [...counts].join(" ");
  };
}
const run = filler();
console.log(run(), "|", run());

const held = new Map<unknown, unknown>();
try {
  held.set("s", 1);
  held.set(undefined, null);
  held.set(3, "three");
} catch (error) {
  console.log("caught", error);
}
console.log(held.size, held.has("s"), held.get(3), held.has("3"));

const maybe = new Map<string | undefined, number | null>();
try {
  maybe.set(undefined, 1);
  maybe.set("x", null);
} finally {
  console.log(maybe.size, maybe.has(undefined), maybe.get("x"));
}
