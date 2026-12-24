// Not mine? the same shapes with nothing unset
class N { next: N | null = null; n = 1; }
const a = new N(); a.next = a; console.log(a);
interface P { n: number }
class L { constructor(public n: number) {} get me(): P { return this; } }
const l = new L(1); console.log(l.me === l);
