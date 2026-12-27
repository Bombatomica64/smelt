import type { Report } from "./report.ts";
export interface Order { id: number; status: "paid" | "open"; report?: Report }
export type Paid = Order & { status: "paid" };
export type Line = { sku: string; n: number };
export class Item { constructor(public n: number) {} big(): boolean { return this.n > 5; } }
