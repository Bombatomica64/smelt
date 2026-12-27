const l = [4, 5];
const k: Record<number, number> = { ...l };
console.log(Object.keys(k).join(), k[1]);
function f(...args: number[]): number { const { ...copy } = args; return Object.keys(copy).length; }
console.log(f(), f(1), f(1, 2));
function g(...args: [x: number, y?: number]): string { const { ...rest } = args; const x = args[0]; return x + ":" + Object.keys(rest).join(); }
console.log(g(1), g(1, undefined), g(1, 2));
const many = { ...l, ...[7], z: 1 };
console.log(JSON.stringify(many));
export {};
