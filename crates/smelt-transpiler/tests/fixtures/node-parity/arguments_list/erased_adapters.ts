function f(a: number, b?: number | null, c: string = "c"): string {
  return `${a} ${b} ${c} ${arguments.length}`;
}
const viaAny: any = f;
const viaUnk = f as unknown as (...x: unknown[]) => string;
const viaFn: Function = f;
const viaRec: Record<string, any> = { f };
const typed: (a: number, b?: number | null, c?: string) => string = f;
for (const g of [viaAny, viaUnk, viaFn, viaRec.f, typed]) {
  console.log(
    g(1),
    g(1, undefined),
    g(1, null),
    g(1, 2, undefined),
    g(1, 2, "z", 5),
    g.length,
    g === f,
    g.name,
  );
}
const parsed = JSON.parse("[1,null]");
console.log(
  viaAny(...parsed),
  f.apply(null, parsed),
  viaAny.apply(null, [1]),
  viaAny.call(null, 1, undefined),
);
console.log(
  typed(1),
  typed(1, undefined),
  typed(1, null, undefined),
  viaUnk(1),
  viaUnk(1, undefined),
);
export {};
