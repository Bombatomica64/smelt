interface Inner { n: number } interface Outer { v: number; inner: Inner | string }
class Cls { static v = 1; static inner: Inner = { n: 1 }; }
const o: Outer = Cls; o.inner = { n: 7 }; console.log(Cls.inner.n); 
export {};
