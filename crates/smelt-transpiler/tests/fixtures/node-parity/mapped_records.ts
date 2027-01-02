// Records that a mapped type makes of another record.
interface Point { readonly x: number; readonly y: number }
type Mutable<T> = { -readonly [K in keyof T]: T[K] };
const moved: Mutable<Point> = { x: 1, y: 2 };
moved.x = 9;
const seen: Point = moved;
moved.y = 7;
console.log(moved, seen.y, seen === moved);

type Maybe<T> = { [K in keyof T]?: T[K] | null };
function fill(base: Point, part: Maybe<Point>): Point {
  return { x: part.x ?? base.x, y: part.y ?? base.y };
}
console.log(fill(moved, { y: null }), fill(moved, { x: 4 }), fill(moved, {}));

type DeepPartial<T> = T extends object ? { [K in keyof T]?: DeepPartial<T[K]> } : T;
interface Config { net: { host: string; port: number }; name: string }
const defaults: Config = { net: { host: "localhost", port: 80 }, name: "app" };
function configured(patch: DeepPartial<Config>): Config {
  return {
    net: { host: patch.net?.host ?? defaults.net.host, port: patch.net?.port ?? defaults.net.port },
    name: patch.name ?? defaults.name,
  };
}
const patch: DeepPartial<Config> = { net: { port: 81 } };
console.log((patch.net?.port ?? 0) + 1, patch.net?.host, patch, Object.keys(patch));
console.log(configured(patch), configured({}), configured({ name: "x" }));

interface User { id: number; name: string; email?: string }
type Draft = Partial<Omit<User, "id">>;
type Head = Pick<User, "id" | "name">;
const draft: Draft = { name: "Ada" };
draft.email = "a@b";
const head: Head = { id: 1, name: "Bo" };
console.log(draft, head.name.length, Object.keys(head), { ...head, ...draft });

type Size = "s" | "m" | "l";
const stock: Record<Size, number> = { s: 1, m: 2, l: 3 };
stock.m += 5;
let sum = 0;
for (const size of ["s", "m", "l"] as const) sum += stock[size];
console.log(stock, sum, stock.s + stock.l, Object.entries(stock).length);

type Flags<T> = { [K in keyof T]: boolean };
const touched: Flags<User> = { id: true, name: false, email: true };
console.log(touched.id && !touched.name, touched);
type Boxed<T> = { [K in keyof T]: { value: T[K] } };
const boxed: Boxed<Head> = { id: { value: 4 }, name: { value: "four" } };
boxed.id.value += 1;
console.log(boxed.id.value * 2, boxed.name.value.length, boxed);

export const shifted = (p: Mutable<Point>, by: number): Mutable<Point> => {
  p.x += by;
  return p;
};
console.log(shifted(moved, 1), seen.x);
