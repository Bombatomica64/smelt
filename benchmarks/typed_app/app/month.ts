import type { Customer, Order, Product } from "./model.ts";

/** One month's exports. */
export interface Month {
  orders: Order[];
  products: Product[];
  customers: Customer[];
  /** Customers who bought in the previous month. */
  previousBuyers: number[];
}
