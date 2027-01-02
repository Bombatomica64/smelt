// Keys added and removed after the object was made, also through a second name.
const rows = [1, 2].map((n) => ({ a: n, b: "k" + n }));
(rows[0] as any).z = 5;
console.log(
  JSON.stringify(rows[0]),
  Object.keys(rows[0]!).join(),
  (rows[0] as any).z,
  "z" in rows[0]!,
);
const second: any = rows[1];
second.z = [1];
second.b = 7;
console.log(JSON.stringify(rows), rows[1]!.b, rows[1]);
delete (rows[0] as any).b;
console.log(
  JSON.stringify(rows[0]),
  rows[0]!.b,
  "b" in rows[0]!,
  Object.keys(rows[0]!).length,
);
const r = Object.assign(rows[1]!, { more: 1 });
console.log(r === rows[1], r.more, JSON.stringify(rows[1]));
const k = "dyn" as string;
(rows[0] as Record<string, unknown>)[k] = true;
console.log(rows[0], JSON.stringify(rows[0]));
function grow(o: object): void {
  Object.assign(o, { g: 1 });
}
const m = [3].map((n) => ({ a: n, b: "q" }))[0]!;
grow(m);
console.log(m, Object.entries(m).length);
export {};
