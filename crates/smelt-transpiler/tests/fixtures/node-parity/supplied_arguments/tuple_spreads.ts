function f(a: number, b: string = "db", c?: boolean): string {
  return `${a} ${b} ${c} ${arguments.length}`;
}
const t2: [number, string] = [1, "x"];
const t1: [number] = [1];
const to: [number, string?, boolean?] = [1];
console.log(f(...t2), f(...t1), f(...to), f(...t2, true), f(...t1, "y", undefined));
const g = (...a: [number, string?, boolean?]) => f(...a);
console.log(g(1), g(1, undefined), g(1, "b", undefined));
const u: unknown[] = [1, undefined];
console.log((f as any)(...u), (f as any)(...u, true), (f as any)(...[], ...u));
export {};
