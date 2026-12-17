import type { Customer, Order, OrderStatus, Product, Region, Sale } from "./app/model.ts";
import type { Month } from "./app/month.ts";

const REGIONS: Region[] = ["north", "south", "east", "west"];
const CATEGORIES = ["garden", "kitchen", "office", "outdoor", "toys"];

/** Lehmer generator. Products stay below 2^53, so f64 and u64 agree. */
class Random {
  state: number;

  constructor(seed: number) {
    this.state = seed;
  }

  below(limit: number): number {
    this.state = (this.state * 48271) % 2147483647;
    return this.state % limit;
  }
}

function status(roll: number): OrderStatus {
  if (roll < 80) return "paid";
  return roll < 95 ? "pending" : "refunded";
}

/** 10,000 order deliveries, 500 products and 2,400 customer entries. */
export function sampleMonth(): Month {
  const random = new Random(20260301);

  const products: Product[] = [];
  for (let i = 0; i < 500; i++) {
    products.push({
      sku: `SKU-${1000 + i}`,
      category: CATEGORIES[random.below(CATEGORIES.length)],
      unitCents: 100 + random.below(20000),
    });
  }

  const customers: Customer[] = [];
  for (let i = 0; i < 2400; i++) {
    const id = i < 2000 ? i + 1 : 1 + random.below(2000);
    customers.push({
      id,
      email: `user${id}@example.com`,
      name: `Customer ${(id * 7919) % 2003}`,
      region: REGIONS[id % 4],
    });
  }

  const orders: Order[] = [];
  for (let i = 0; i < 10000; i++) {
    if (i % 20 === 19) {
      orders.push(orders[random.below(orders.length)]); // redelivery
      continue;
    }
    const customerId = 1 + random.below(1900);
    orders.push({
      id: 50000 + i,
      customerId,
      // The last 20 listed products never sell; SKU-1500 and up are not listed.
      sku: `SKU-${random.below(100) === 0 ? 1500 + random.below(9) : 1000 + random.below(480)}`,
      quantity: 1 + random.below(5),
      region: REGIONS[customerId % 4],
      status: status(random.below(100)),
    });
  }

  const previousBuyers: number[] = [];
  for (let id = 1; id <= 2000; id += 1 + random.below(3)) previousBuyers.push(id);

  return { orders, products, customers, previousBuyers };
}

/** The sales `reportSales` finds in `month`, joined without a library. */
export function sampleSales(month: Month): Sale[] {
  const products = new Map<string, Product>();
  for (const product of month.products) products.set(product.sku, product);
  const seen = new Set<number>();
  const sales: Sale[] = [];
  for (const order of month.orders) {
    if (seen.has(order.id)) continue;
    seen.add(order.id);
    const product = products.get(order.sku);
    if (order.status !== "paid" || product === undefined) continue;
    sales.push({
      orderId: order.id,
      customerId: order.customerId,
      sku: order.sku,
      category: product.category,
      region: order.region,
      quantity: order.quantity,
      revenueCents: order.quantity * product.unitCents,
    });
  }
  return sales;
}
