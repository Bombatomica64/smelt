// A getter under a name the program computes can answer any read.
let n = 0;
const key = ["da", "x"].join("").slice(0, 2) + "y";
const o: any = { get [key]() { return ++n; } };
console.log(o.day, n, o.day, n);
console.log(o.day - o.day, n);
console.log(o.other || o.day, n);
export {};
