// A keyed write through `any` adds the property its record does not declare, and `delete` removes it.
interface P {
  a: number;
  b?: string;
  c?: number;
}
const p: P = { a: 1 };
const ks = ["b", "a", "zz", "c"];
for (const k of ks) (p as any)[k] = k === "a" ? 7 : k === "c" ? undefined : "v";
console.log(p.a, p.b, p.c, Object.keys(p).join(), "c" in p, JSON.stringify(p));
delete (p as any)[ks[0]!];
delete (p as any)[ks[2]!];
console.log(Object.keys(p).join(), "b" in p, p.b);
class C {
  n = 1;
  o?: string;
}
const c = new C();
(c as any)["o"] = "set";
(c as any)["extra"] = 1;
console.log(c.o, Object.keys(c).join(), (c as any).extra);
