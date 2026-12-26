// Arithmetic and order of values no type knows: each is what Number makes of it.
const values: any[] = [3, "4", null, undefined, true, [5], [], [1, 2], {}, new Date(7)];
for (const v of values) {
  console.log(v * 2, v - 1, v / 2, v % 2, v > 2, v <= 0, 2 < v, -v);
}
function scaled(v: any, by: number): number {
  return v * by;
}
function ordered(v: any, limit: number | undefined): boolean {
  return v < limit!;
}
console.log(values.map((v) => scaled(v, 10)));
console.log(ordered(null, 1), ordered([0], 1), ordered("", 1), ordered(undefined, 1), ordered("0x1", 2));
function product<T>(x: T): number {
  return (x as any) * 2;
}
console.log(product(4), product("5"), product(null), product([6]));
let total: any = 1;
total *= "3" as any;
total -= null as any;
console.log(total, (null as any) + 1, (undefined as any) + 1, ("a" as any) + 1);
function less(a: any, b: any): string { return `${a < b} ${a <= b} ${a > b} ${a >= b}`; }
const plain: any = {};
console.log(less([10], [9]), less([1, 2], [1, 3]), less("10", [9]), less([10], 9), less(plain, plain), less(plain, "a"), less(plain, 1));
console.log(less(new Date(1), new Date(2)), less(new Date(1), 1), less(new Error("a"), new Error("b")), less(null, undefined));
