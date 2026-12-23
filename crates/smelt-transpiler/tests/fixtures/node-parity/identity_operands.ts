// An identity operation tells two equal objects apart wherever its operands
// are read from, behind an optional, in a union arm and through a type
// parameter.
interface P { x: number }
interface W { p: P; q?: P; u: P | string }
const a: P = { x: 1 };
const w: W = { p: a, q: a, u: a };
console.log(w.p === a, w.q === a, w.u === a, w.u === "s", w.q !== undefined);
const xs: P[] = [{ x: 1 }, { x: 1 }];
function pick(v: P): string {
  switch (v) {
    case xs[0]: return "first";
    case xs[1]: return "second";
    default: return "none";
  }
}
console.log(pick(xs[1]!), pick({ x: 1 }));
function has<T>(items: T[], item: T): boolean { return items.includes(item); }
function at<T>(items: T[], item: T): number { return items.indexOf(item); }
function same<T>(l: T, r: T): boolean { return l === r; }
interface G { y: number }
const gs: G[] = [{ y: 1 }, { y: 1 }];
console.log(has(gs, { y: 1 }), at(gs, gs[1]!), same(gs[0]!, gs[1]!), same(gs[0]!, gs[0]!));
function distinct<T>(items: T[]): number { return new Set(items).size; }
function viaGeneric<U>(items: U[]): number { return at(items, items[1]!); }
interface H { z: number }
const hs: H[] = [{ z: 1 }, { z: 1 }];
console.log(viaGeneric(hs));
interface K { k: number }
const ks: K[] = [{ k: 1 }, { k: 1 }];
console.log(distinct([ks[0]!, ks[1]!, ks[0]!]), Object.is(ks[0], ks[1]), ks.lastIndexOf(ks[0]!));
const compare = (l: K, r: K): boolean => l !== r;
console.log(compare(ks[0]!, ks[1]!), compare(ks[1]!, ks[1]!));

// A value asked only whether it is absent, or what it holds, is not compared.
interface Plain { z: number }
const plains: Plain[] = [{ z: 1 }];
function missing<T>(value: T): boolean { return value === undefined || value === null; }
console.log(missing(plains[0]!), plains.findIndex((item) => item.z === 1));
