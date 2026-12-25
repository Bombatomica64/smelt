// A narrowed list element and entry that a second name changed since:
// what is only looked at is what is there, and a use that needs the number throws.
type V = number | string;
const wide = (v: V): string => `w${v}`;
function list(o: V[], p: V[], i: number): void {
  if (typeof o[i] !== "number") return;
  p[i] = "s";
  console.log(o[i], o[i]!, o[i] ?? "none", true ? o[i] : 1);
  console.log(wide(o[i]), typeof o[i], o[i] === 1, `${o[i]}`);
}
function record(o: Record<string, V>, p: Record<string, V>, k: string): void {
  if (typeof o[k] !== "number") return;
  p[k] = "s";
  console.log(o[k], o[k]!, o[k] ?? "none", true ? o[k] : 1);
  console.log(wide(o[k]), typeof o[k], o[k] === 1, `${o[k]}`);
}
function dotted(o: Record<string, V>, p: Record<string, V>): void {
  if (typeof o.k !== "number") return;
  p.k = "s";
  console.log(o.k, o.k!, o.k ?? "none", true ? o.k : 1);
  console.log(wide(o.k), typeof o.k, o.k === 1, `${o.k}`);
}
function needs(o: V[], p: V[]): void {
  if (typeof o[0] !== "number") return;
  p[0] = "s";
  try { console.log(o[0].toFixed(1)); } catch (e) { console.log(e instanceof TypeError); }
}
const a: V[] = [1]; list(a, a, 0); list([1], a, 0);
const r: Record<string, V> = { k: 1 }; record(r, r, "k"); record({ k: 1 }, r, "k");
const d: Record<string, V> = { k: 1 }; dotted(d, d); dotted({ k: 1 }, d);
const n: V[] = [1]; needs(n, n);
