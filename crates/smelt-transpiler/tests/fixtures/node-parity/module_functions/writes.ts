// A write through an arrow reaches the caller's object.
interface A { size: number }
interface Holder { shape: A }
const f = (s: A): void => { s.size += 1; s.size++; };
const g = (h: Holder): void => { h.shape.size = 14; };
function run(): void { const a: A = { size: 1 }; f(a); console.log(a.size); const h: Holder = { shape: a }; g(h); console.log(h.shape.size, a.size); }
run();
export {};
