export namespace A {
  export let x = 1;
  export let s = "a";
  export var v = 2;
  export let n = 0;
  x = 7;
  x += 1;
  x++;
}
console.log("in block", A.x);
export namespace A {
  A.x = A.x * 10;
  A.s += "z";
}
console.log("later block", A.x, A.s);
A.x = 50;
A.s += "b";
A.v++;
--A.x;
console.log("module level", A.x, A.s, A.v);
const c = Date.now() > 0;
if (c) {
  A.x = 60;
}
for (let i = 0; i < 3; i++) {
  A.n += i;
}
let k = 0;
while (k < 2) {
  A.n++;
  k++;
}
try {
  A.x *= 2;
  throw new Error("e");
} catch {
  A.x -= 1;
} finally {
  A.n = A.n * 10;
}
switch (A.x) {
  case 119:
    A.v = 5;
    break;
  default:
    A.v = 0;
}
console.log("nested", A.x, A.n, A.v);
[A.x, A.n] = [A.n, A.x];
console.log("destructured", A.x, A.n);
export namespace B.C {
  export let depth = 1;
}
B.C.depth = 3;
export namespace B {
  B.C.depth += 4;
}
console.log("nested namespace", B.C.depth);
export let plain = 1;
plain = 9;
console.log("plain", plain);
export function readAll(): string {
  return `${A.x} ${A.s} ${A.v} ${A.n} ${B.C.depth} ${plain}`;
}
// Written here, read by no function: only the importer sees these.
export let unread = 1;
unread = 4;
unread += 2;
export namespace Q {
  export let q = 1;
}
Q.q = 8;
