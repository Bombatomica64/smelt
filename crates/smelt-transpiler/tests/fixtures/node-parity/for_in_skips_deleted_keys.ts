// `for...in` visits the keys an object had when the loop began, but not one deleted before its
// turn. A key added meanwhile is not visited; `Object.keys` is a list of its own.
function other(r: Record<string, number>, o: Record<string, number>): string {
  let s = "";
  for (const k in r) { s += k + " "; delete o["c"]; }
  return s;
}
const r1 = { a: 1, b: 2, c: 3, d: 4 };
console.log(other(r1, r1));
function added(r: Record<string, number>): string {
  let s = "";
  for (const k in r) { s += k + " "; r["z" + k] = 1; delete r["b"]; }
  return s + Object.keys(r).length;
}
console.log(added({ a: 1, b: 2, c: 3 }));
function again(r: Record<string, number>): string {
  let s = "";
  for (const k in r) { s += k + " "; if (k === "a") { delete r["c"]; r["c"] = 9; delete r["b"]; } }
  return s;
}
console.log(again({ a: 1, b: 2, c: 3, d: 4 }));
function ints(r: Record<number, string>): string {
  let s = "";
  for (const k in r) { s += k + " "; if (k === "1") delete r[7]; }
  return s;
}
console.log(ints({ 9: "i", 7: "g", 1: "a" }));
function mixed(r: Record<string, number>): string {
  let s = "";
  for (const k in r) { s += k + " "; delete r["2"]; delete r["x"]; }
  return s;
}
console.log(mixed({ y: 1, x: 2, "2": 3, "1": 4 }));
function erased(o: any): string {
  let s = "";
  for (const k in o) { s += k + " "; delete o.b; }
  return s;
}
console.log(erased({ a: 1, b: "x", c: true }));
function array(xs: number[]): string {
  let s = "";
  for (const i in xs) { s += i + ":" + xs[i] + " "; if (i === "1") xs.pop(); if (i === "0") xs.push(9); }
  return s;
}
console.log(array([1, 2, 3]));
function snap(r: Record<string, number>): string {
  let s = "";
  for (const k of Object.keys(r)) { s += k + " "; delete r["c"]; }
  return s;
}
console.log(snap({ a: 1, b: 2, c: 3 }));
interface Opt { a?: number; b?: number; c?: number }
function opt(o: Opt): string {
  let s = "";
  for (const k in o) { s += k + " "; delete o.c; }
  return s;
}
console.log(opt({ a: 1, b: 2, c: 3 }));
function called(r: Record<string, number>, f: () => void): string {
  let s = "";
  for (const k in r) { s += k + " "; f(); }
  return s;
}
const r2: Record<string, number> = { a: 1, b: 2, c: 3 };
console.log(called(r2, () => { delete r2.b; }));
function skip(r: Record<string, number>): string {
  let s = "";
  for (const k in r) { if (k === "b") continue; s += k + r[k] + " "; delete r["b"]; }
  return s;
}
console.log(skip({ a: 1, b: 2, c: 3 }));
let kk = "";
const r3: Record<string, number> = { a: 1, b: 2, c: 3 };
for (kk in r3) { delete r3["b"]; }
console.log(kk);
function whole(r: Record<string, number>): string {
  let s = "";
  let cur = r;
  for (const k in cur) { s += k + " "; cur = {}; delete r["b"]; }
  return s;
}
console.log(whole({ a: 1, b: 2, c: 3 }));

// Nothing deletes here, so nothing has to be asked.
function plain(r: Record<string, number>): string {
  let s = "";
  for (const k in r) {
    s += `${k}${r[k]} `;
    r[k] = 0;
  }
  return s;
}
console.log(plain({ a: 1, b: 2 }));

// A number names the property its text names.
const byNumber: Record<number, string> = { 1: "a", 7: "g" };
const seven = 7;
console.log(7 in byNumber, delete byNumber[seven], seven in byNumber, 1 in byNumber);
