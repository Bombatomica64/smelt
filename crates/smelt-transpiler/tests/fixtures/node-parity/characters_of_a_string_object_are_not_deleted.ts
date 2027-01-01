const s = new String("abc");
console.log(delete (s as any)[0], delete (s as any).length, delete (s as any)[7], delete (s as any).foo);
console.log(Reflect.deleteProperty(s, "0"), Reflect.deleteProperty(s, "9"));
const key = "1"; console.log(delete (s as any)[key], s[1], s.length);
const o: any = { a: 1 }; console.log(delete o.a, o);
