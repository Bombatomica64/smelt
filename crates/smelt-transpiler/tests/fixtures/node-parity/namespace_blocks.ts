import type { Shop as Other } from "./orders.ts";
import * as orders from "./orders.ts";

namespace Shop {
  interface Line { sku: string }
  export interface Order { id: number; first: Line }
  export const one = (): Order => ({ id: 1, first: { sku: "s" }, total: 5, last: { cents: 3 } });
}
namespace Shop {
  interface Line { cents: number }
  export interface Order { total: number; last: Line }
  export const two = (o: Order): number => o.id + o.total + o.last.cents;
  export const line = (): Line => ({ cents: 7 });
}
const order = Shop.one();
order.last.cents += 1;
order.first.sku += "!";
console.log(Shop.two(order), order.first.sku, Shop.line().cents, Object.keys(order).join());

// Only types: the namespace is no value.
namespace Types {
  interface Hidden { a: number }
  export interface Shown { x: Hidden }
  export type Id = string;
}
namespace Types {
  interface Hidden { b: string }
  export interface Shown { y: Hidden; id: Id }
}
namespace Types.Deep { export interface Leaf { n: number } }
namespace Types { export namespace Deep { export interface Leaf { m: number } } }
const shown: Types.Shown = { x: { a: 1 }, y: { b: "b" }, id: "i" };
const leaf: Types.Deep.Leaf = { n: 1, m: 2 };
shown.x.a++;
shown.y.b += "c";
console.log(shown.x.a, shown.y.b, shown.id, leaf.n + leaf.m);

// The later block adds a member at the type parameter of the first.
namespace Box { export interface Of<T> { value: T } }
namespace Box {
  export interface Of<T> { tag: string; all: T[] }
  export function make<T>(value: T): Of<T> { return { value, tag: "t", all: [value] }; }
}
const box = Box.make(3);
box.all.push(4);
console.log(box.value.toFixed(1), box.tag, box.all.length);

// An enum and a class that a block keeps to itself.
namespace Kinds {
  enum Tag { X = 1 }
  export const low = Tag.X;
  class P { constructor(public v: number) {} }
  export const number = () => new P(2);
}
namespace Kinds {
  enum Tag { X = 5 }
  export const high = Tag.X;
  class P { constructor(public w: string) {} }
  export const text = () => new P("q");
}
console.log(Kinds.low, Kinds.high, Kinds.number().v, Kinds.text().w);

// A namespace of another module with the same name and the same type in it.
const other = orders.make("n");
other.quantity += 1;
const others: Other.Order[] = [other];
const named = new Map<string, Other.Order>([["k", other]]);
function first<T>(items: T[]): T { return items[0]; }
console.log(first(others).quantity, named.get("k")?.name, orders.kind().word, first([order]).id);
