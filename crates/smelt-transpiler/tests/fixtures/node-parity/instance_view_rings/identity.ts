interface Loop { self: Loop; n: number }
class Knot { owner?: Knot; last: Knot | null = null; constructor(public n: number) {} get self(): Loop { return this; } }
export function owned(k: Knot, l: Loop | undefined): boolean { return k.self === k.owner; }
export function last(k: Knot, l: Loop | undefined): boolean { return l !== k.last; }
export function held(k: Knot, ls: (Loop | undefined)[]): number { return ls.indexOf(k); }
const k = new Knot(1); const o = new Knot(2);
console.log(owned(k, k), last(k, undefined), last(k, k), held(k, [undefined, o, k]));
k.owner = k; k.last = k; console.log(owned(k, k), last(k, undefined), last(k, k), last(k, o), held(k, [undefined, o]));
