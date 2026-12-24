// A tuple changed as an array: a position can hold another arm, or nothing.
function attempt(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, e instanceof TypeError ? "TypeError" : "other"); }
}
const p: [string, number] = ["a", 1];
const q = p;
p.reverse();
attempt("read", () => q[0]);
attempt("text", () => `${q[1]}`);
attempt("use", () => q[0].toUpperCase());
attempt("same", () => (q[0] as unknown) === 1);
attempt("json", () => JSON.stringify(q));
const s: [string, number] = ["b", 2];
const t = s;
s.pop();
attempt("length", () => t.length as number);
attempt("gone", () => t[1]);
attempt("gone use", () => t[1].toFixed(2));
attempt("gone test", () => t[1] === undefined);
attempt("list", () => t);
const [first, second] = t;
attempt("destructured", () => second);
attempt("first", () => first);
s.push(7);
attempt("back", () => t[1] + 1);
const n: [number, number] = [1, 2];
const m = n;
n.length = 0 as 2;
attempt("empty", () => m[0]);
attempt("empty sum", () => m[0] + 1);
attempt("empty join", () => m.join());
let i = 0;
const sw: [number, number] = [5, 6];
attempt("other", () => sw[1 - i]);
i = 3;
attempt("outside", () => sw[1 - i]);
