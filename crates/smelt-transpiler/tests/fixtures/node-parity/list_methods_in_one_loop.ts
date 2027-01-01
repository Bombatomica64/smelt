// List methods in a row, and loops over what they answer. Some are one loop in the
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

// Loops over what the methods answer.
function loops(xs: Row[]): number {
  let sum = 0;
  for (const q of xs.filter((r) => r.qty > 1).map((r) => r.qty)) {
    if (q === 7) continue;
    sum += q;
  }
  for (const r of xs.filter((r) => r.qty > 1)) {
    if (r.id > 3) break;
    console.log(r.name, r.tags.length);
  }
  const later: (() => string)[] = [];
  for (const name of xs.map((r) => r.name)) {
    later.push(() => name + sum);
  }
  console.log(later.map((f) => f()).join(" "));
  outer: for (const a of xs.map((r) => r.id)) {
    for (const b of xs.filter((r) => r.id !== a).map((r) => r.qty)) {
      if (b === a) continue outer;
      if (a + b > 10) break outer;
      console.log(a, b);
    }
  }
  for (const r of xs.filter((r) => r.qty > 2)) {
    r.qty += 1;
  }
  for (const r of xs.filter((r) => r.id > 2)) {
    xs.push({ ...r, id: 0 });
    if (xs.length > 9) break;
  }
  console.log(xs.map((r) => `${r.id}:${r.qty}`).join());
  for (const r of xs.filter((r) => r.id > 0)) {
    try {
      if (r.id === 2) throw new Error("two");
      if (r.id === 3) return r.qty;
    } catch {
      console.log("caught");
    }
  }
  return -1;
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

// A row seen as a record keyed by name is still the row, and a new record is not one.
function byName(xs: Row[]): Record<string, number> {
  const view = xs[1] as unknown as Record<string, number>;
  xs.filter((r) => r.qty > 1).forEach((r) => { view["qty"] = 0; console.log(r.id); });
  console.log(xs.map((r) => r.qty).join());
  const sums: Record<string, number> = {};
  for (const r of xs.filter((r) => r.qty > 0)) sums[r.name] = (sums[r.name] ?? 0) + r.qty;
  let list = [1, 2, 3];
  console.log(list.map((x) => { list = [7]; return x; }).map((x) => x * 2).join(), list);
  return sums;
}

ends(rows(), 2);
order(rows());
writes();
throws(rows());
console.log(loops(rows()));
holes();
const given = rows();
more(given, { a: 1, b: 2, c: 3 }, (x) => { if (given.length < 20) given.push(given[0]); return x; });
console.log(byName(rows()));
