import type { Order } from "./model.ts";
import { partition } from "./part.ts";
console.log("report runs");
export interface Report { good: Order[]; bad: Order[] }
export function report(orders: Order[]): Report { const [good, bad] = partition(orders, o => o.ok); return { good, bad }; }
