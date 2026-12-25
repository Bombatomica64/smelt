import type { Base } from "./types.ts";
import type { More } from "./more.ts";
export function poke(x: Base & More): void { const m: More = x; m.more += 100; x.base += "!"; }
export function total(x: More & Base): number { return x.more; }
