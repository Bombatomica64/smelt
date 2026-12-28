class K { static v = 1; static w = "x"; static f(): number { return 2; } }
class Sub extends K { static u = 3; }
interface Shape { v: number }
function show(shape: Shape): void { console.log(shape, [shape], { shape }); }
show(K);
show(Sub);
show({ v: 4 });
interface Holder { shape: Shape; n: number }
function wrap(shape: Shape): Holder { return { shape, n: 1 }; }
console.log(wrap(K).shape.v, wrap(K));
export {};
