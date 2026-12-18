import * as a from "liba";
import * as b from "libb";

export function whole(): string {
  return [a.pick([1]), b.pick([1]), a.ops.pick(), b.ops.pick(), a.LIMIT, b.LIMIT].join();
}
export function built(): string {
  return [new a.Box(1).get(), new b.Box("x").get()].join();
}
export function kind(v: unknown): string {
  return v instanceof b.Box ? v.get() : "no";
}
