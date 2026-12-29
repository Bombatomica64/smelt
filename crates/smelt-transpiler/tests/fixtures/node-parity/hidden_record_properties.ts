// A typed record, a typed dictionary and an instance hide a property as an erased object does.
interface P {
  a: number;
  b?: string;
}
const p: P = { a: 1, b: "s" };
Object.defineProperty(p, "b", { enumerable: false });
console.log(p, p.b, Object.keys(p).join(), JSON.stringify(p), { ...p });
const keys: string[] = [];
for (const k in p) keys.push(k);
console.log(
  keys.join(),
  Object.getOwnPropertyDescriptor(p, "b"),
  Object.getOwnPropertyDescriptor(p, "a")?.value,
);
const q: Record<string, number> = { x: 1 };
Object.defineProperty(q, "z", { value: 1 });
console.log(q, q.z, Object.keys(q).length, Object.values(q).join(), JSON.stringify(q), "z" in q, {
  ...q,
});
class C {
  n = 1;
  get m() {
    return 2;
  }
}
const c = new C();
Object.defineProperty(c, "secret", { value: 7 });
console.log(
  c,
  (c as any).secret,
  Object.keys(c).join(),
  JSON.stringify(c),
  Object.getOwnPropertyDescriptor(c, "m"),
);
export {};
