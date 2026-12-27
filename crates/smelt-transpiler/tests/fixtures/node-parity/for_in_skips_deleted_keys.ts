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

// Only the loop that deletes converts what it walks again: these do not.
function indexes(xs: number[]): string {
  let s = "";
  for (const i in xs) s += `${i}${xs[i]} `;
  return s;
}
function names(o: Opt): string {
  let s = "";
  for (const k in o) s += `${k} `;
  return s;
}
console.log(indexes([5, 6]), names({ a: 1, c: 2 }));

// The object is deleted from under another name, found in another object, or by a method.
const named: Opt = { a: 1, b: 2, c: 3 };
const other2 = named;
let seen = "";
for (const k in named) {
  seen += k;
  delete other2.b;
}
const shelf: { held: Opt } = { held: { a: 1, b: 2, c: 3 } };
function shelved(o: Opt): string {
  let s = "";
  for (const k in o) {
    s += k;
    delete shelf.held.c;
  }
  return s;
}
class Box {
  item: Opt = { a: 1, b: 2, c: 3 };
  drop(): void {
    delete this.item.b;
  }
  walk(): string {
    let s = "";
    for (const k in this.item) {
      s += k;
      this.drop();
    }
    return s;
  }
}
const list = [1, 2, 3, 4];
const same = list;
for (const i in list) {
  seen += i;
  same.pop();
}
console.log(seen, shelved(shelf.held), new Box().walk());

// Whether anything went is not how many keys there are: each of these changes `r` once.
function once(r: Record<string, number>, change: () => void): string {
  let s = "";
  for (const k in r) {
    s += k;
    if (k === "b") change();
  }
  return `${s}:${Object.keys(r).join("")}`;
}
const back: Record<string, number> = { a: 1, b: 2, c: 3, d: 4 };
console.log(once(back, () => { delete back.c; back.c = 5; }));
const visited: Record<string, number> = { a: 1, b: 2, c: 3, d: 4 };
console.log(once(visited, () => { delete visited.a; }));
const swapped: Record<string, number> = { a: 1, b: 2, c: 3, d: 4 };
console.log(once(swapped, () => { delete swapped.c; swapped.z = 5; }));
const missing: Record<string, number> = { a: 1, b: 2, c: 3, d: 4 };
console.log(once(missing, () => { delete missing.q; }));
const alias = swapped;
console.log(once(alias, () => { delete swapped.d; swapped.d = 1; delete swapped.z; }));

// The keys were gone before the loop began, and more go in a loop inside it.
const inner: Record<string, number> = { a: 1, b: 2, c: 3, d: 4 };
delete inner.a;
inner.a = 1;
let pairs = "";
for (const k in inner) {
  for (const j in inner) {
    pairs += `${k}${j} `;
    if (k === "c") delete inner.d;
  }
}
console.log(pairs);

// More removals than a small counter holds.
const busy: Record<string, number> = { a: 1, b: 2, c: 3 };
let many = "";
for (const k in busy) {
  many += k;
  if (k !== "a") continue;
  for (let i = 0; i < 65536; i++) {
    busy.t = i;
    delete busy.t;
  }
  delete busy.b;
}
for (const k in busy) {
  many += k;
  delete busy.c;
}
console.log(many);
