import { pick, conv, sum, isOne, now, LIMIT, TABLE, LIST, Mode, Box, ops } from "libb";
import type { Item, Pair } from "libb";

export function called(): string {
  return [pick([1]), conv(1), conv("seven"), sum(4, 5), now()].join();
}
export function guarded(v: unknown): string {
  return isOne(v) ? v.toFixed(1) : "no";
}
export function read(): string {
  return [LIMIT, TABLE.x, LIST.length, Mode.On, ops.K, ops.pick()].join();
}
export function typed(item: Item, pair: Pair): string {
  return item.name + pair.first + pair.second + new Box(pair.first).get();
}
