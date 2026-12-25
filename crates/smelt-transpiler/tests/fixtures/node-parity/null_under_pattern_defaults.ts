function tuple(u: [number, number | null]): void { const [d, e = 3] = u; console.log(d, e); }
function object(o: { a: number | null; b?: number | null }): void { const { a = 5, b = 7 } = o; console.log(a, b); }
function list(xs: (number | null)[]): void { const [x = 1, y = 2] = xs; console.log(x, y); }
function param({ a = 4 }: { a?: string | number | null }): void { console.log(a); }
function assigned(o: { a?: number | null }): void { let a: number | null = 0; ({ a = 9 } = o); console.log(a); }
tuple([1, null]); object({ a: null }); object({ a: 1, b: null }); list([null]); list([null, null]);
param({ a: null }); param({}); assigned({ a: null }); assigned({});
function both(u: [number, (number | null)?]): void { const [d, e = 3] = u; console.log(d, e); }
both([1, null]); both([1]); both([1, 4]);
