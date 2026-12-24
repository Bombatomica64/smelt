interface Circle { kind: "circle"; r: number }
interface Square { kind: "square"; s: number }
type Shape = Circle | Square;
type Named = Shape & { name: string };
function area(x: Named): string {
  const n: { name: string } = x; n.name += "!";
  if (x.kind === "circle") return `${x.name} ${x.r * 3}`;
  return `${x.name} ${x.s * x.s}`;
}
const c: Named = { kind: "circle", r: 2, name: "c" };
console.log(area(c), c.name);
console.log(area({ kind: "square", s: 3, name: "s" }), JSON.stringify(c));
type Round = Shape & { kind: "circle" };
const round: Round = { kind: "circle", r: 9 }; console.log(round.r);
const all: Named[] = [c, { kind: "square", s: 1, name: "z" }];
for (const x of all) { switch (x.kind) { case "circle": x.r = 0; break; case "square": x.s = 5; break; } }
console.log(JSON.stringify(all));
type Maybe = (Circle | null) & (Square | null | Circle);
const mb: Maybe = null; console.log(mb);
const p: Named = JSON.parse('{"kind":"square","s":4,"name":"p"}');
console.log(area(p));
type Two = (Circle | Square) & ({ t: "x"; x: number } | { t: "y"; y: string });
function two(t: Two): string { return t.kind + (t.t === "x" ? t.x : t.y); }
console.log(two({ kind: "circle", r: 1, t: "x", x: 5 }), two({ kind: "square", s: 1, t: "y", y: "yy" }));
