type Nested = number | Nested[];
const total = (n: Nested): number => (typeof n === "number" ? n : n.reduce<number>((sum, item) => sum + total(item), 0));
const deep: Nested = [1, [2, [3, 4]], 5];
console.log(total(deep), deep);
console.log([1, [2, [3]]].flat());
const pairs: Nested[] = [[1, 2], 3];
for (const pair of pairs) console.log(Array.isArray(pair) ? pair.length : -pair);
const [head, ...tail] = pairs;
console.log(head, tail);
const grown: Nested = []; let inner: Nested[] = grown; for (let i = 0; i < 3; i++) { const next: Nested[] = []; inner.push(i, next); inner = next; }
console.log(JSON.stringify(grown), total(grown));
type Mode = "on" | "off";
type Expr = "zero" | "one" | { op: "add" | "mul"; args: Expr[] };
const show = (m: Mode): string => (m === "on" ? "ON" : "OFF");
console.log(show("on"), show("off"));
const ev = (e: Expr): number => {
  if (e === "zero") return 0;
  if (e === "one") return 1;
  const parts = e.args.map(ev);
  switch (e.op) { case "add": return parts.reduce((a, b) => a + b, 0); case "mul": return parts.reduce((a, b) => a * b, 1); }
};
const e: Expr = { op: "add", args: ["one", "zero", { op: "mul", args: ["one", "one"] }] };
console.log(ev(e), JSON.stringify(e), e);
type Css = Mode | Css[];
const flat = (c: Css): Mode[] => (typeof c === "string" ? [c] : c.flatMap(flat));
const css: Css = ["on", ["off", ["on"]]];
console.log(flat(css), flat(css).map(show).join(""));
