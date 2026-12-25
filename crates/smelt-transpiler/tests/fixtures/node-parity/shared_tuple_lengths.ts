// Writes, length changes and names the scan has to know as such.
function attempt(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, e instanceof TypeError ? "TypeError" : "other"); }
}
const a: [number, number] = [1, 2];
const a2 = a;
const b: [number, string] = [1, "b"];
const b2 = b;
console.log(b2, b2[0] + 1);
const c: [string, number] = ["c", 1];
const c2 = c;
const loose: any = c;
loose[1] = 8;
console.log(c2[1] + 1, loose === c2);
const d: [number, number] = [3, 4];
const d2 = d;
console.log(d2, d2 === d);
const e: [number, number?] = [1, 2];
const e2 = e;
console.log(e2[1], e2.length);
const g: [number, number] = [1, 2];
const g2 = g;
g.push(3); console.log(g2.length as number, g2);
g.splice(0, 2); console.log(g2.length as number, g2);
g.unshift(8, 9); g.pop(); console.log(g2);
g.length = 0 as 2; console.log(g2);
attempt("emptied", () => g2[0].toFixed(1));
const h: [number, number] = [2, 1];
const h2 = h;
h.sort(); console.log(h2); h.fill(4); console.log(h2);
const [one, two] = h2;
console.log(one + two);
function swap(t: [string, number], u: [string, number]): void { [t[0], u[0]] = [u[0], t[0]]; }
const k: [string, number] = ["k", 1], l: [string, number] = ["l", 2];
const pairs = [k, l];
swap(k, l);
console.log(pairs, pairs[0] === k);
