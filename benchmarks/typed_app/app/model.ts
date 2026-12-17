export type Region = "north" | "south" | "east" | "west";
export type OrderStatus = "paid" | "pending" | "refunded";

export interface Product {
  sku: string;
  category: string;
  unitCents: number;
}

export interface Customer {
  id: number;
  email: string;
  name: string;
  region: Region;
}

export interface Order {
  id: number;
  customerId: number;
  sku: string;
  quantity: number;
  region: Region;
  status: OrderStatus;
}

/** A paid order joined with its product. */
export interface Sale {
  orderId: number;
  customerId: number;
  sku: string;
  category: string;
  region: Region;
  quantity: number;
  revenueCents: number;
}

export interface ProductTotal {
  sku: string;
  units: number;
  revenueCents: number;
}

/** What one customer bought. */
export interface Account {
  customerId: number;
  name: string;
  region: Region;
  orders: number;
  spentCents: number;
}
