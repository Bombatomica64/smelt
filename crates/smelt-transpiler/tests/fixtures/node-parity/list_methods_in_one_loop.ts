// List methods in a row. Some are one loop in the
// generated program; each prints what Node prints, in the same order.

type Row = { id: number; qty: number; name: string; tags: string[] };

function rows(): Row[] {
  return [
    { id: 1, qty: 3, name: "ada", tags: ["x", "y"] },
    { id: 2, qty: 1, name: "bob", tags: [] },
    { id: 3, qty: 7, name: "cleo", tags: ["z"] },
    { id: 4, qty: 5, name: "dora", tags: ["x"] },
  ];
}

function log<T>(label: string, value: T): T {
  console.log(label, value);
  return value;
}

// Every way to end.
function ends(xs: Row[], least: number): void {
  const many = (r: Row): boolean => r.qty > least;
  console.log(xs.filter(many).map((r) => r.qty).reduce((a, q) => a + q, 0));
  console.log(xs.filter(many).map((r) => r.qty).reduce((a, q) => a * q));
  console.log(xs.map((r) => r.qty).reduce((a, q, i) => a + q * i, 0));
  console.log(xs.map((r) => r.qty).reduce((a, q, i) => a + q * i));
  console.log(xs.filter(many).map((r) => r.name).join("-"));
  console.log(xs.filter(many).map((r) => r.qty).join());
  console.log(xs.map((r) => r.qty > 2).join("|"));
  console.log(xs.filter(many).length, xs.filter((r) => r.qty > 99).length);
  console.log(xs.filter(many).length > 0, xs.filter((r) => r.qty > 99).length === 0);
  console.log(xs.map((r) => r.name).some((n) => n.length > 3), xs.map((r) => r.name).every((n) => n.length > 3));
  console.log(xs.map((r) => r.name).find((n) => n.length > 3), xs.map((r) => r.name).find((n) => n.length > 9));
  console.log(xs.filter(many).find((r) => r.id > 1)?.name, xs.filter(many).findIndex((r) => r.id > 3));
  console.log(Math.max(...xs.filter(many).map((r) => r.qty)), Math.min(4, ...xs.map((r) => r.qty)));
  console.log(Math.max(...xs.filter((r) => r.qty > 99).map((r) => r.qty)));
  console.log(xs.flatMap((r) => r.tags).filter((t) => t !== "y"), xs.filter(many).flatMap((r) => r.tags).join(""));
  console.log(xs.filter((r, i) => i > 0 && many(r)).map((r, i) => `${i}${r.name}`));
  console.log(xs.map((r) => r.name).filter((n, i) => i % 2 === 0).map((n) => n.toUpperCase()));
  console.log([...xs.filter(many).map((r) => r.id)], new Set(xs.map((r) => r.qty > 2)).size);
}

// The order of what shows.
function order(xs: Row[]): void {
  console.log(xs.filter((r) => log("keep", r.id) > 1).map((r) => r.name).join());
  console.log(xs.filter((r) => r.id > 1).map((r) => log("map", r.name)).length);
  console.log(xs.map((r) => log("first", r.id)).map((i) => log("second", i * 2)).length);
  console.log(xs.map((r) => log("all", r.id)).some((i) => i > 1));
  console.log(xs.map((r) => r.id).some((i) => log("until", i) > 1));
  console.log(xs.map((r) => log("each", r.id)).find((i) => i === 2));
  xs.filter((r) => r.qty > 2).forEach((r, i) => console.log("visit", i, r.name));
  xs.map((r) => log("made", r.id)).forEach((i) => console.log("seen", i));
}

// What one callback writes and another reads.
function writes(): void {
  let total = 0;
  console.log(rows().filter((r) => r.qty > total).map((r) => (total += r.qty)));
  const xs = rows();
  console.log(xs.filter((r) => r.qty > 2).map((r) => { r.qty = 0; return r.id; }), xs.map((r) => r.qty));
  const ys = rows();
  const next = (i: number): void => { ys[(i + 1) % ys.length]!.qty = 9; };
  console.log(ys.filter((r) => r.qty < 9).map((r) => { next(r.id - 1); return r.id; }));
  const zs = [1, 2, 3];
  console.log(zs.filter((z) => z > 1).map((z) => { zs.push(z); return z; }), zs);
  const ns = [1, 2, 3];
  const loose: any = ns;
  console.log(ns.filter((n) => n > 1).map((n) => { loose[2] = 9; loose.push(n); return n; }), ns);
  let separator = "a";
  console.log(zs.map((z) => { separator = `${z}`; return z; }).join(separator));
}

// Where a callback throws.
function throws(xs: Row[]): void {
  const strict = (r: Row): boolean => {
    if (r.id === 3) throw new Error(`no ${r.name}`);
    return true;
  };
  for (const run of [
    () => xs.filter(strict).map((r) => r.id).length,
    () => xs.map((r) => log("before", r.id)).filter((i) => { if (i === 2) throw new Error("two"); return true; }).length,
    () => xs.filter((r) => r.qty > 99).map((r) => r.qty).reduce((a, q) => a + q),
  ]) {
    try {
      console.log(run());
    } catch (error) {
      console.log((error as Error).message);
    }
  }
}

function isOpen(r: Row): boolean {
  return atLeast(r.qty, 3);
}

function atLeast(n: number, least: number): boolean {
  return n >= least;
}

function shown(r: Row): number {
  console.log("shown", r.name);
  return r.id;
}

function strictly(r: Row): boolean {
  if (r.id === 3) throw new Error(`not ${r.name}`);
  return r.qty > 0;
}

function keep(list: number[], n: number): number {
  list.push(n);
  return n;
}

function put(list: number[], at: number, n: number): number {
  list[at] = n;
  return n;
}

function close(r: Row): Row {
  r.qty = 0;
  return r;
}

function depth(n: number): number {
  return n > 0 ? 1 + depth(n - 1) : 0;
}

class Scale {
  of(r: Row): number {
    return r.qty;
  }
}

class Emptying extends Scale {
  of(r: Row): number {
    r.qty -= 1;
    return r.qty;
  }
}

// Callbacks that call a function of the program.
function calls(xs: Row[], by: Scale): void {
  console.log(xs.filter((r) => isOpen(r)).map((r) => r.name).join());
  console.log(xs.filter((r) => isOpen(r)).map((r) => shown(r)).length);
  console.log(xs.map((r) => shown(r)).map((i) => { console.log("then", i); return i; }).length);
  console.log(xs.map((r) => shown(r)).some((i) => i > 1));
  for (const run of [
    () => xs.filter((r) => strictly(r)).map((r) => r.id).length,
    () => xs.map((r) => shown(r)).filter((i) => i > 0).length,
    () => xs.filter((r) => strictly(r)).map((r) => shown(r)).length,
  ]) {
    try {
      console.log(run());
    } catch (error) {
      console.log((error as Error).message);
    }
  }
  const kept: number[] = [];
  console.log(xs.filter((r) => kept.length < 2).map((r) => keep(kept, r.id)), kept);
  const slots = [0, 0, 0];
  console.log(xs.filter((r) => slots[0] < 2).map((r) => put(slots, 0, r.id)), slots);
  console.log(xs.filter((r) => r.id > 1).map((r) => put(slots, 1, r.id)), slots);
  const ns = [1, 2, 3];
  console.log(ns.filter((n) => n > 1).map((n) => keep(ns, n * 2)), ns);
  console.log(ns.filter((n) => n > 1).map((n) => put(ns, 4, n * 3)), ns);
  console.log(ns.map((n) => put(ns, 2, n + 5)).filter((n) => n > 6), ns);
  console.log(xs.filter((r) => r.qty > 0).map((r) => depth(r.qty)));
  console.log(xs.filter((r) => r.qty > 4).map((r) => by.of(r)), xs.map((r) => by.of(r)).join());
  const next = xs.slice(1);
  console.log(xs.filter((r) => r.qty > 0).map((r) => close(next[r.id % 3]!).id), xs.map((r) => r.qty));
}

type Entry = { row: Row; label: string; tags: string[] };

// Callbacks that make an object, which has the record itself and not a copy.
function objects(xs: Row[]): void {
  console.log(xs.filter((r) => r.qty > 2).map((r) => ({ id: r.id })));
  const out = xs.filter((r) => r.qty > 2).map((r): Entry => ({ row: r, label: `${r.id}:${r.name}`, tags: r.tags }));
  console.log(out.length, out[0]!.row === xs[0], out[1]!.row === xs[2], out[0]!.tags === xs[0]!.tags);
  out[0]!.row.qty = 50;
  out[1]!.tags.push("new");
  console.log(xs[0]!.qty, xs[2]!.tags);
  const made = xs.map((r) => ({ row: r, id: r.id })).filter((e) => e.id > 1);
  console.log(made[0]!.row === xs[1], made.map((e) => e.row).every((r, i) => r === xs[i + 1]));
  const again = xs.map((r) => ({ key: r.name, size: r.tags.length })).filter((e) => e.size > 0);
  again[0]!.size = 9;
  console.log(again.map((e) => `${e.key}${e.size}`).join());
  console.log(xs.filter((r) => r.qty > 2).map((r) => { r.qty = 1; return { id: r.id, qty: r.qty }; }), xs.map((r) => r.qty));
}

// `flatMap` reads the list it is answered, whoever writes it later. So does what turns an
// item or an answer into `any`.
function flattened(xs: Row[]): void {
  const few = ["p"];
  const many = ["q", "r"];
  const pick = (r: Row): string[] => (r.id === 1 ? few : many);
  console.log(xs.flatMap(pick).map((t) => { many[0] = "w"; return t; }), many);
  console.log(xs.flatMap(pick).map((t) => { many.push("x"); return t; }), many.length);
  const lists = [["a"], ["b"]];
  console.log(lists.flatMap((l) => l).map((t) => { lists[1].push("c"); return t; }), lists);
  console.log(lists.flatMap((l) => l).map((t) => { lists[1][0] = "d"; return t; }), lists);
  console.log(xs.flatMap((r) => r.tags).map((t) => { xs[2].tags.push("e"); return t; }), xs[2].tags.length);
  console.log(xs.map((r) => { xs[0].tags[0] = r.name; return r; }).flatMap((r) => r.tags).length);
  console.log(xs.flatMap((r) => r.tags).map((t) => t.toUpperCase()).filter((t) => t !== "E").join());
  console.log(xs.flatMap((r): string | string[] => (r.id === 1 ? "one" : many)).map((t) => { many[1] = "y"; return t; }));
  const rest: unknown[] = lists.map((l): unknown => l).map((l) => { lists[1][0] += "!"; return l; });
  console.log(rest);
  console.log(lists.map((l) => { lists[0][0] += "?"; return l; }).map((l: unknown) => l));
  console.log(lists.map((l) => { lists[1][0] += "?"; return l; }).reduce((all: unknown[], l) => all.concat(l), lists));
}

// A list of numbers with holes.
function holes(): void {
  const xs: number[] = [1, 2];
  xs[4] = 5;
  console.log(xs.map((x) => x * 2).length, xs.filter(() => true).length);
  console.log(xs.map((x) => x * 2).filter(() => true).length, xs.map((x) => x + 1).join());
  let called = 0;
  xs.map((x) => x + 1).forEach(() => { called += 1; });
  console.log(called, xs.map((x) => x + 1).every((x) => x > 0), xs.map((x, i) => i).reduce((a, i) => a + i, 0));
  console.log(xs.map((x) => x * 2).some((x) => x > 9), xs.map((x) => x * 2).filter((x, i) => i < 5).map((x, i) => x + i).join());
  console.log(xs.map((x) => x * 2).findIndex((x) => x > 9), xs.map((x) => x * 2).every((x, i) => x === [2, 4, 0, 0, 10][i]));
  console.log(xs.map((x) => xs[x + 7]).some((x) => x === undefined), xs.map((x) => x).reduce((a, x, i) => a + i, 0));
}

// What a callback may do besides reading its item.
function more(xs: Row[], o: Record<string, number>, g: (x: number) => number): void {
  console.log(Object.keys(o).filter((k) => o[k] > 1).map((k) => k + "=" + o[k]).join("&"));
  console.log(Object.entries(o).filter(([, v]) => v > 1).map(([k, v]) => `${k}:${v}`).join());
  console.log(["a", undefined, "b"].filter(Boolean).map((x) => x).join("+"));
  console.log(new Set(xs.map((r) => r.qty % 2)).size, new Set(xs.map((r) => r.name[0])).has("b"));
  console.log(xs.map((r) => g(r.qty)).filter((q) => q > 4).length, xs.length);
  console.log(xs.filter((r) => r.id > 0).map((r) => g(r.qty)).length, xs.length);
  const ns = [1, 2, 3, 4, 5];
  const pops = (x: number): number => { ns.pop(); return x; };
  console.log(ns.map((x) => pops(x)).map((x) => x * 2).length, ns);
  console.log(ns.filter((x) => pops(x) > 0).map((x, i) => x + i).join(), ns);
  for (const n of [5, 6, 7].map((x) => { ns.push(x); return g(x); }).filter((x) => x !== 6)) console.log(n, ns.length);
  const wanted = [1, 4];
  console.log(xs.filter((r) => { const id = r.id; return wanted.some((w) => w === id); }).map((r) => r.name));
  const kept: Row[] = [];
  xs.filter((r) => r.id > 2).forEach((r) => kept.push(r));
  kept[0].qty = 70;
  console.log(xs[2].qty, kept.length);
  let limit = 2;
  const over = (r: Row): boolean => r.id > limit;
  console.log(xs.filter(over).map((r) => { limit = r.id; return r.id; }), limit);
  console.log(xs.slice(1).map(function () { return arguments.length; }).join());
}

// A row seen as a record keyed by name is still the row.
function byName(xs: Row[]): Record<string, number> {
  const view = xs[1] as unknown as Record<string, number>;
  xs.filter((r) => r.qty > 1).forEach((r) => { view["qty"] = 0; console.log(r.id); });
  console.log(xs.map((r) => r.qty).join());
  const sums: Record<string, number> = {};
  console.log(xs.filter((r) => r.qty > 0).map((r) => { sums[r.name] = (sums[r.name] ?? 0) + r.qty; return r.id; }).join());
  let list = [1, 2, 3];
  console.log(list.map((x) => { list = [7]; return x; }).map((x) => x * 2).join(), list);
  console.log(list.filter((x) => x > 1).map((x) => { list = [8]; return x; }).join(), list);
  return sums;
}

ends(rows(), 2);
order(rows());
writes();
throws(rows());
calls(rows(), new Scale());
calls(rows(), new Emptying());
objects(rows());
flattened(rows());
holes();
const given = rows();
more(given, { a: 1, b: 2, c: 3 }, (x) => { if (given.length < 20) given.push(given[0]); return x; });
console.log(byName(rows()));
