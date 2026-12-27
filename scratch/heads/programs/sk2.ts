interface Inner { n: number } interface Outer { v: number; inner?: Inner }
class Cls { static v = 1; }
const held: any = Cls; const o: Outer = held; const i: Inner = { n: 1 };
o.inner = i; o.inner.n = 5; console.log(i.n, o.inner === i, o.inner.n, held.inner.n);
export {};
