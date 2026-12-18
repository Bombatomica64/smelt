let x: number;
try { x = JSON.parse("7") as number; } catch { x = 0; }
function get(): number { return x; }
console.log(get());
let a: number, b: number;
[a, b] = [1, 2];
function sum(): number { return a + b; }
function first(): number { return a; }
console.log(sum(), first());
let label: string;
for (const s of ["p", "q"]) { label = s; }
function lab(): string { return label; }
console.log(lab());
