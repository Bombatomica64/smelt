import { Order, make } from "./shop";
import { big } from "./model";
import type { Order as Size } from "./model";
const s: Size = { size: 4 };
const o: Order = make("a");
const p = new Order("b");
console.log(big(s), o.label(), p.label());
