interface S { size: number; n: number }
let step = 1;
const o: S = { get size() { return ++step; }, n: 1 };
console.log(o.size, o.size);
const l: { size: number } = o; console.log(l.size, step); step = 10; console.log(o.size, l.size, l === o);
export {};
