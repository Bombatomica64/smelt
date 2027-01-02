// Literals asserted `as const` are records and lists of records.
const limits = { retries: 3, mode: "fast", net: { host: "h", port: 80 } } as const;
console.log(limits.retries + 1, limits.mode.length, limits.net.port * 2, limits);
const rows = [{ kind: "a", n: 1 }, { kind: "b", n: 2 }] as const;
for (const row of rows) console.log(row.n + 1, row.kind.toUpperCase());
console.log(rows.map((row) => row.n * 2), rows[1].kind, rows.length, rows);
function last<T>(items: readonly T[]): T[] {
  return items.slice(-1);
}
console.log(last(rows).map((row) => row.n + 1), last(rows)[0] === rows[1]);
function groupBy<T, K extends string>(items: readonly T[], key: (item: T) => K): Partial<Record<K, T[]>> {
  const out: Partial<Record<K, T[]>> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}
const groups = groupBy([...rows, { kind: "a", n: 3 } as const], (row) => row.kind);
console.log(groups, groups.a?.map((row) => row.n + 1));
// Keys are read at run time, positions have several types, an array inside an object.
const colours = { red: "#f00", blue: "#00f" } as const;
type Colour = keyof typeof colours;
const of = (name: Colour): string => colours[name];
console.log(Object.keys(colours), of("red"), Object.entries(colours).length);
const mixed = [{ a: 1 }, { b: "x" }] as const;
console.log(mixed[0].a + 1, mixed[1].b.length, mixed);
const menu = { title: "m", items: ["x", "y"], sizes: [1, "l"] } as const;
console.log(menu.items.map((item) => item.length), menu.sizes[0] + 1, menu);
const steps = [{ name: "in", n: 1 }, { name: "out", n: 2 }] as const;
for (const step of steps) console.log(step.n + 1, step.name.toUpperCase());
