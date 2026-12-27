// Functions printed inside a record and a list.
export {};
function run(x: number): number { return x; }
const box = { run, n: 1 };
console.log(box, [run]);
