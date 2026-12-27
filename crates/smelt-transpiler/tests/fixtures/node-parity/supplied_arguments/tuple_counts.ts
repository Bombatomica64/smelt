function a(...args: [x: number, y?: number]): string { const [x, ...rest] = args; return x + ":" + rest.length; }
console.log(a(1), a(1, undefined), a(1, 2));
function b(...args: [x: number, y?: number]): string { return `${args}`; }
console.log(b(1), b(1, undefined), b(1, 2));
function c(...args: [x: number, y?: number]): string { return JSON.stringify({ args }); }
console.log(c(1), c(1, undefined), c(1, 2));
function d(...args: [x: number, y?: number]): [x: number, y?: number] { return args; }
console.log(d(1).length, d(1, undefined).length);
function e(...args: [x: number, y?: number]): number { let n = 0; for (const i in args) n += Number(i) + 1; return n; }
console.log(e(1), e(1, undefined));
function f(...args: [x: number, y?: number]): string { const o = { ...args }; return Object.keys(o).join(); }
console.log(f(1), f(1, undefined));
const g = (...args: [x: number, y?: number]) => { const t = args; return () => t.length; };
console.log(g(1)(), g(1, undefined)());
console.log(d(1), d(1, undefined));
export {};
