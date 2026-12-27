/** Changes of a frozen object that a closure captured, one of each kind, and of a value
 *  that only the run time knows the object of. */
function t(f: () => unknown): string { try { const r = f(); return "ok " + JSON.stringify(r); } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
class P { n = 1; constructor(public list: number[]) {} bump(): number { this.n += 1; return this.n; } }
interface A { kind: "a"; n: number; list: number[] }
interface B { kind: "b"; n: number; text?: string }
function captured(): void {
  const dict: Record<string, number> = { a: 1 }, more: Record<string, number> = { a: 2, b: 3 };
  const object: { a: number; b?: number } = { a: 1 }, items = [3, 1, 2], point = new P([1]);
  let union: A | B = { kind: "a", n: 1, list: [1] };
  const change: (() => unknown)[] = [
    () => { dict.a = 2; }, () => { dict["b"] = 2; }, () => delete dict.a, () => Object.assign(dict, more), () => Object.assign(dict, { z: 1 }, more),
    () => { object.a = 2; }, () => { object.b = 2; }, () => Object.assign(object, { a: 5 }),
    () => { items[0] = 9; }, () => { items[3] = 9; }, () => items.push(4), () => items.sort(), () => { items.length = 2; },
    () => { point.n = 7; }, () => point.bump(), () => Object.assign(point, { n: 8 }), () => { point.list.push(2); },
    () => { union.n += 1; }, () => { if (union.kind === "b") union.text = "t"; },
  ];
  console.log(change.map(t).join("\n"));
  console.log(dict, object, items, point, union);
  Object.freeze(dict); Object.freeze(object); Object.freeze(items); Object.freeze(point); Object.freeze(union);
  console.log(change.map(t).join("\n"));
  console.log(dict, object, items, point, union);
  union = { kind: "b", n: 1 };
  Object.preventExtensions(union);
  console.log(change.slice(-2).map(t).join("\n"), union);
}
captured();
let order = "";
const say = (n: number): number => { order += String(n); return n; };
const shut = Object.freeze([1]) as number[];
console.log(t(() => { shut[1.5] = say(3); }), t(() => { shut[-1] = say(4); }), t(() => { shut[-2] = say(5); }), order);
function set<T extends { n: number }>(value: T, n: number): T { value.n = n; return value; }
const shared: A = { kind: "a", n: 1, list: [] }, either: A | B = shared, maybe: A | B | string | undefined = shared;
Object.freeze(either);
console.log(t(() => set(shared, 2)), t(() => set(either, 2)), t(() => set({ n: 1 }, 2)), t(() => set(new P([]), 3)), t(() => set(Object.freeze(new P([])) as P, 3)));
console.log(Object.isFrozen(shared), Object.isFrozen(either), Object.isFrozen(maybe), t(() => { if (typeof maybe === "object") maybe.n = 3; }));
function first<T>(xs: T[], value: T): T[] { xs[0] = value; return xs; }
console.log(t(() => first([1], 2)), t(() => first(Object.freeze(["a"]) as string[], "b")), t(() => first<A | B>([either], { kind: "b", n: 2 })));
class Holder<T extends { n: number }> { constructor(public held: T) {} bump(): number { this.held.n = 5; return this.held.n; } }
console.log(t(() => new Holder(Object.freeze(new P([])) as P).bump()), t(() => new Holder(new P([])).bump()), t(() => new Holder(either).bump()), t(() => new Holder({ n: 1 }).bump()));
export {};
