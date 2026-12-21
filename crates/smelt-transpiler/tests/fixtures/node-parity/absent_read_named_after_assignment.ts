// A reader stored only after the binding is assigned can run from there on,
// when the binding is assigned.
let x: number;
function get(): number { return x; }
x = 2;
const readers: Array<() => number> = [get];
console.log(readers[0]!());
