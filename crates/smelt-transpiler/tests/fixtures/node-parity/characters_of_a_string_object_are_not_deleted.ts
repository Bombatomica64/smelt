export {};
const s = new String("abc");
function refused(act: () => boolean): string {
  try { return String(act()); } catch (error) { return (error as Error).message; }
}
console.log(refused(() => delete (s as any)[0]), refused(() => delete (s as any).length));
console.log(delete (s as any)[7], delete (s as any).foo);
console.log(Reflect.deleteProperty(s, "0"), Reflect.deleteProperty(s, "9"));
const key = "1"; console.log(refused(() => delete (s as any)[key]), s[1], s.length);
const o: any = { a: 1 }; console.log(delete o.a, o);
