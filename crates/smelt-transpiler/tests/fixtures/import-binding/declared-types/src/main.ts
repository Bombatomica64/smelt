import { partition } from "liba";
import type { Order as Purchase } from "./model.ts";
import { Item, type Line } from "./model.ts";
function split(orders: Purchase[]): [Purchase[], Purchase[]] { return partition(orders, o => o.status === "paid"); }
const orders: Purchase[] = [{ id: 1, status: "paid" }, { id: 2, status: "open" }];
const [paid, open] = split(orders);
const lines: Line[] = [{ sku: "a", n: 1 }, { sku: "b", n: 9 }];
const [few] = partition(lines, l => l.n < 5);
const items = [new Item(3), new Item(7)];
const [big, small] = partition(items, i => i.big());
const [later] = partition((o: Purchase) => o.id > 1)(orders);
paid[0].id = 10; few[0].sku = "A"; big[0].n = 70; later[0].id = 20;
console.log(orders.map(o => o.id).join(), lines[0].sku, items[1].n, open[0] === orders[1], paid[0] === orders[0], few[0] === lines[0], big[0] === items[1], small[0].n, later[0] === orders[1]);
const [again] = partition(orders, o => o.status === "open");
console.log(again[0] === orders[1]);
