// A function with parameters of its own where a function of a rest list goes.
function total(value: (...args: number[]) => number): number { return value(1, 2, 3); }
console.log(total(function (a, b) { return a * 10 + b; }));
console.log(total(function (a, b, c) { return a * 100 + b * 10 + c; }));
console.log(total(function () { return 7; }), total((a, b) => a - b));
const held: { f: (...args: string[]) => string } = { f: function (a: string, b: string) { return b + a; } };
console.log(held.f("x", "y"));
export {};
