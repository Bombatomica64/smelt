interface Loop { self: Loop; n: number }
class Knot { owner?: Knot; last: Knot | null = null; constructor(public n: number) {} get self(): Loop { return this; } }
function owned(k: Knot, l: Loop | undefined): boolean { return k.self === k.owner; }
function last(k: Knot, l: Loop | undefined): boolean { return l !== k.last; }
function held(k: Knot, ls: (Loop | undefined)[]): number { return ls.indexOf(k); }
const k0 = new Knot(1); console.log(owned(k0, k0), last(k0, k0), held(k0, [k0]));
