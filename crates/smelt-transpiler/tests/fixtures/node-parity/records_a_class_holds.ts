/** A class seen through an interface that has a property of another record type. */
interface Inner { n: number } interface Outer { v: number; inner?: Inner }
class Bare { static v = 1; } class Given { static v = 1; static inner: Inner = { n: 1 }; } class Read { static v = 3; }
const read: Outer = Read; console.log(read.v, read.inner === undefined);
const bare: Outer = Bare, one: Inner = { n: 1 }; bare.inner = one; bare.inner.n = 5;
console.log(one.n, bare.inner === one, (Bare as Outer).inner!.n, (Bare as Outer).inner === one);
const given: Outer = Given, two: Inner = { n: 7 }; given.inner = two; two.n = 8;
console.log(Given.inner.n, given.inner === two, given.inner === Given.inner);
delete bare.inner; console.log(bare.inner, "inner" in Bare, one.n);
// Whoever has the class sees which keys it has, also after a delete.
interface Tagged { v: number; tag?: string } class Bore { static v = 1; }
const bore: Tagged = Bore; bore.tag = "x"; delete bore.tag; console.log("tag" in Bore, bore.tag);
bore.tag = undefined; console.log("tag" in Bore, bore.tag);
const plain: Tagged = { v: 2 }; plain.tag = "y"; delete plain.tag; console.log(plain, JSON.stringify(plain));
export {};
