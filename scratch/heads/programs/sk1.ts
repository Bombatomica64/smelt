interface Inner { n: number } interface Outer { v: number; inner?: Inner }
class Cls { static v = 1; }
const o: Outer = Cls; const i: Inner = { n: 1 };
o.inner = i; o.inner.n = 5; console.log(i.n, o.inner === i, o.inner.n, (Cls as Outer).inner!.n);
export {};
