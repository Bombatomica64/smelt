// A copy of a `String` object: its characters are read-only properties of its own.
const keysOf = (v: any): string[] => [Object.keys(v).join(), Reflect.ownKeys(v).map(String).join()];
function copyProperties(target: any, source: any = target): void {
  const keys = [...Object.keys(source), ...Object.getOwnPropertySymbols(source)];
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i]!;
    const descriptor = Object.getOwnPropertyDescriptor(target, key);
    console.log(String(key), JSON.stringify(descriptor));
    if (descriptor == null || descriptor.writable) {
      target[key] = source[key];
    }
  }
}
function clone<T>(v: T): T {
  if (v instanceof String) {
    const result = new String(v.valueOf()) as T;
    copyProperties(result, v);
    return result;
  }
  return v;
}
const a = new String("test");
const b = clone(a);
console.log(a === b, a.valueOf() === b.valueOf(), typeof b, b.length, (b as any)[0]);
console.log(keysOf(a), keysOf(b));
for (const key of ["1", "length", "9", "extra"]) console.log(key, JSON.stringify(Object.getOwnPropertyDescriptor(Object("ab"), key)));
