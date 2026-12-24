interface Loop { self: Loop; n: number }
class Knot { owner?: Knot; constructor(public n: number) {} get self(): Loop { return this; } }
const knot = new Knot(7);
function owned(k: Knot): boolean { return k.self === k.owner; }
console.log(owned(knot), knot.owner === knot.self);
knot.owner = knot;
console.log(owned(knot), knot.owner === knot.self, knot.self.self !== knot.owner);
const other: Loop | undefined = knot.owner;
console.log(other === knot.owner, knot.owner === other);
