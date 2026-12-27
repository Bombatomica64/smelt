interface Inner { n: number } interface Outer { v: number; inner?: Inner }
class Cls { static v = 1; }
const o: Outer = Cls; console.log(o.v, o.inner === undefined);
const u: any = Cls; console.log(typeof u);
export {};
