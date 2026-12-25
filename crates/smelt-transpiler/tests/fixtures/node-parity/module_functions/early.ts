// A call before the arrow has its value throws what Node throws.
function call(): number { return later(1); }
function read(): (n: number) => number { return later; }
for (const f of [call, () => read()(2)]) {
  try { console.log(f()); } catch (e) { console.log(e instanceof ReferenceError, (e as Error).message); }
}
const nested = (): number => later(3);
try { console.log(nested()); } catch (e) { console.log(e instanceof ReferenceError, (e as Error).message); }
const later = (n: number): number => n * 2;
console.log(call(), read()(2), nested());
export {};
