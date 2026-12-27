// A proxy seen as a typed record still answers by its traps.
const proxied = <T, K>(handler: (name: T) => K): Record<string, K> =>
  new Proxy({}, { get: (_target, name: any) => handler(name) });

const numbers = proxied((name: string) => name.length);
console.log(numbers.abc, numbers["z"], Object.keys(numbers).length);
const mixed = proxied((name: string) => {
  if (name === "x") return 2;
  if (name === "getName") return () => "radash";
  return undefined;
}) as any;
console.log(mixed.x, mixed.getName(), mixed.nil);

function watch(): void {
  const log: string[] = [];
  const store: Record<string, number> = { a: 1 };
  const watched: Record<string, number> = new Proxy(store, {
    get: (target, name: string) => {
      log.push(`get ${name}`);
      return target[name] * 10;
    },
    set: (target, name: string, value: number) => {
      log.push(`set ${name}`);
      target[name] = value;
      return true;
    },
    has: (target, name) => {
      log.push(`has ${String(name)}`);
      return name in target;
    },
    deleteProperty: (target, name: string) => {
      log.push(`delete ${name}`);
      delete target[name];
      return true;
    },
  });
  const total = (record: Record<string, number>): number => record.a + record.b;
  watched.b = 4;
  console.log(total(watched), store.b, "b" in watched, "c" in watched);
  delete watched.a;
  console.log(store, "a" in watched);
  console.log(log.join("; "));
  const again: any = watched;
  again.c = 7;
  console.log(store.c, watched.c);
}
watch();
