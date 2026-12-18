// A function passed to a call, or stored in an object, may run from there on:
// a read it makes before the binding is initialized throws, as in Node.
function show(): void {
  console.log(counter.n);
}
try {
  [1].forEach(() => show());
} catch (e) {
  console.log(String(e));
}
const counter = make();
function make(): { n: number } {
  console.log("make");
  return { n: 1 };
}
show();

function read(): number {
  return a;
}
const table = { run: read };
try {
  console.log(table.run());
} catch (e) {
  console.log(String(e));
}
const a = 1;
console.log(table.run());

try {
  console.log([1].map(() => K));
} catch (e) {
  console.log(String(e));
}
const K = 5;
console.log([1].map(() => K).join(","));

// A callback that does not read early: the initializer runs once.
let calls = 0;
function peek(): void {
  if (calls > 0) {
    console.log(once.n);
  }
}
[1].forEach(() => peek());
const once = build();
function build(): { n: number } {
  calls++;
  console.log("build");
  return { n: 7 };
}
peek();
console.log(calls);
