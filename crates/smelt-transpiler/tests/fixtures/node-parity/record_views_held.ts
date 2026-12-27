// One record held in a class, a list, a record, a promise and a record of functions:
// each place it is read from gives the same object.
type Shape = Record<string, number> | Record<string, number[]> | Map<string, number>;
class Store { data: Shape = {}; as<T extends Shape>(): T { return this.data as T; } }
const store = new Store();
const counts = store.data as Record<string, number>;
counts["a"] = 1;
console.log(JSON.stringify(store.data), JSON.stringify(store.as<Record<string, number>>()));
const deep: Record<string, Record<string, string> | Record<string, number>> = {};
const inner: Record<string, string> = { x: "1" };
deep["in"] = inner;
((deep["in"] as Record<string, string> | Record<string, number>) as Record<string, number>)["y"] = 2;
console.log(JSON.stringify(inner), JSON.stringify(deep), Object.keys(inner));
const list: (Record<string, string> | Record<string, number>)[] = [inner, { t: 7 }];
((list[0] as Record<string, string> | Record<string, number>) as Record<string, number>)["flag"] = 3;
console.log(JSON.stringify(inner), JSON.stringify(list));
const { x, ...rest } = { x: "1", y: "2" } as Record<string, string>;
console.log(x, JSON.stringify(rest));
const fns: Record<string, () => number> | Record<string, string> = {};
(fns as Record<string, () => number>)["go"] = () => 4;
console.log((fns as Record<string, () => number>)["go"]!(), Object.keys(fns));
async function later(): Promise<Record<string, string> | Record<string, number>> { return inner; }
const got = (await later()) as Record<string, number>;
got["late"] = 9;
console.log(JSON.stringify(inner), got === (inner as unknown));
export {};
