// The descriptors of all own properties, in order, with accessors and symbols.
const sym = Symbol("s");
const o = { a: 1, get b() { return 2; }, [sym]: "t" };
const all = Object.getOwnPropertyDescriptors(o);
console.log(Object.keys(all).join(), all.a.value, all.a.writable, all.b.get !== undefined, all[sym].value, Reflect.ownKeys(all).length);
class C { x = 1; static s = 2; m() { return 3; } }
console.log(Object.keys(Object.getOwnPropertyDescriptors(new C())).join(), (Object.getOwnPropertyDescriptors([1, 2]) as any).length.value);
const frozen = Object.getOwnPropertyDescriptors(Object.freeze({ z: 0 })); console.log(frozen.z.writable, frozen.z.configurable, frozen.z.enumerable);
const copied = Object.defineProperties({} as { a: number }, all); console.log(copied.a, Object.keys(copied).join());
const via = [{ q: 1 }, { r: 2 }].map(Object.getOwnPropertyDescriptors); console.log(via.map((d) => Object.keys(d).join()).join());
