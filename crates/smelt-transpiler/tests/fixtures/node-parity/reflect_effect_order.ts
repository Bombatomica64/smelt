// What an operand reads before `Reflect.set` or `Object.defineProperty` is the value it had then.
const t: any = { a: 1 };
const r = { a: 1 };
console.log(t.a, Reflect.set(t, "a", 2), t.a);
console.log(r.a, Reflect.set(r, "a", 3), r.a);
console.log(t.a, Reflect.deleteProperty(t, "a"), t.a);
const s = { a: 1 };
console.log(s.a, Object.defineProperty(s, "a", { value: 4, enumerable: true }) === s, s.a);
interface P {
  a: number;
  b?: string;
}
const p: P = { a: 1 };
Object.defineProperty(p, "a", { value: 4, enumerable: true });
console.log(p.a);
const later = { a: 1 };
Object.defineProperty(later, "a", { value: 4, enumerable: true });
console.log(later.a);
