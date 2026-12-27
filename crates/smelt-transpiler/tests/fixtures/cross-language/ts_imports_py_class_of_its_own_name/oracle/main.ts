import { Order, make } from "./shop.ts";
import { big } from "./model.ts";
import type { Order as Size } from "./model.ts";
const s: Size = { size: 4 };
const o: Order = make("a");
const p = new Order("b");
console.log(big(s), o.label(), p.label());
