// B: the parameter sits only inside a union.
interface Parcel { id: number; weight: number }
interface Ticket { code: string; seat: number }
function gather<V>(...parts: Array<V[] | null | ((a: V, b: V) => boolean)>): V[] {
  let same = (a: V, b: V) => a === b;
  const out: V[] = [];
  for (const part of parts) if (typeof part === "function") same = part;
  for (const part of parts) {
    if (part === null || typeof part === "function") continue;
    for (const value of part) if (!out.some((seen) => same(seen, value))) out.push(value);
  }
  return out;
}
function through<W>(items: W[], same: (a: W, b: W) => boolean): W[] { return gather(items, null, items, same); }
const shared: Parcel = { id: 1, weight: 4 };
const got = gather([shared], [{ id: 1, weight: 7 }, { id: 2, weight: 5 }], (a, b) => a.id === b.id);
got[0].weight = 40;
console.log(shared.weight, got.length, got[1].weight);
console.log(through([{ code: "a", seat: 1 }, { code: "a", seat: 2 }] as Ticket[], (a, b) => a.code === b.code).map((t) => t.seat));
const loose: unknown[] = JSON.parse("[1,1,2]");
console.log(gather(loose).length);
