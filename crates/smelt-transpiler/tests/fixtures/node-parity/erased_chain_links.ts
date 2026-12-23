// Links after a `?.`, on a member that is itself erased: an absent start ends the chain, an absent member throws.
interface Holder { bag: any; count: number; typed?: { bag: any } }
function deep(o: Holder | undefined): string { return String(o?.bag.x?.y); }
function call(o: Holder | undefined): string { return String(o?.bag.x?.()); }
function index(o: Holder | undefined, k: string): string { return String(o?.bag[k]?.[0]); }
function cast(o: Holder | undefined): string | undefined { return (o?.bag.name as string | undefined); }
function typed(o: Holder | undefined): string { const v: string | undefined = o?.typed?.bag.name; return String(v); }
function three(o: Holder | undefined): string { return String(o?.bag.x.y?.z); }
function method(o: Holder | undefined): string { return String(o?.bag.list?.map((n: number) => n + 1)); }
function chained(o: Holder | undefined): string { return String(o?.bag.list?.map((n: number) => n + 1).join("-")); }
function slot(o: Holder | undefined): string { return String(o?.bag.list?.slice(1)?.[0]); }
function keyed(o: Holder | undefined, k: string): string { return String(o?.bag[k]?.concat([8])); }
function caught(o: Holder | undefined, f: (o: Holder | undefined) => string | undefined): string {
  try { return String(f(o)); } catch (e) { return (e as Error).message; }
}
const full: Holder = { bag: { x: { y: 1 }, name: "n", k: [7], list: [1, 2] }, count: 1, typed: { bag: { name: "t" } } };
const empty: Holder = { bag: undefined, count: 0 };
for (const o of [undefined, full, empty]) {
  console.log(caught(o, deep), caught(o, (h) => index(h, "k")), caught(o, cast), caught(o, typed), caught(o, three), caught(o, method),
    caught(o, chained), caught(o, slot), caught(o, (h) => keyed(h, "k")));
}
console.log(caught(undefined, call), caught({ bag: { x: () => 3 }, count: 0 }, call), caught(empty, call));
