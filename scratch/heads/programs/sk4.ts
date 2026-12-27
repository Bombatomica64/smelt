interface Inner { n: number } interface Outer { v: number; inner: Inner }
class Cls { static v = 1; static inner: Inner = { n: 1 }; }
const o: Outer = Cls; const i: Inner = { n: 7 }; o.inner = i; i.n = 8; console.log(Cls.inner.n, o.inner === i);
const u: any = Cls; u.inner = { n: 9 }; console.log(Cls.inner.n, o.inner.n);
export {};
