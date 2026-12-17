import { difference, entries, groupBy, indexBy, map, partition, pipe, sortBy, sumBy, take, uniqueBy } from "remeda";
import type { Order, Product, ProductTotal, Region, Sale } from "./model.ts";

/** The order feed redelivers; the first copy of an order wins. */
export function dropRedeliveries(orders: Order[]): Order[] {
  return uniqueBy(orders, order => order.id);
}

export function splitPaid(orders: Order[]): [paid: Order[], open: Order[]] {
  return partition(orders, order => order.status === "paid");
}

/** Join paid orders with their product. Orders for an unlisted SKU are left out. */
export function priceOrders(paid: Order[], products: Product[]): Sale[] {
  const bySku = indexBy(products, product => product.sku);
  const sales: Sale[] = [];
  for (const order of paid) {
    const product = bySku[order.sku];
    if (product === undefined) continue;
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

export function totalRevenue(sales: Sale[]): number {
  return sumBy(sales, sale => sale.revenueCents);
}

export function salesByRegion(sales: Sale[]): Partial<Record<Region, Sale[]>> {
  return groupBy(sales, sale => sale.region);
}

export function largestFirst(sales: Sale[]): Sale[] {
  return sortBy(sales, [sale => sale.revenueCents, "desc"], sale => sale.orderId);
}

export function topProducts(sales: Sale[], limit: number): ProductTotal[] {
  return pipe(
    sales,
    groupBy(sale => sale.sku),
    entries(),
    map(([sku, lines]) => ({
      sku,
      units: sumBy(lines, line => line.quantity),
      revenueCents: sumBy(lines, line => line.revenueCents),
    })),
    sortBy([product => product.revenueCents, "desc"], product => product.sku),
    take(limit),
  );
}

export function unsoldSkus(products: Product[], sales: Sale[]): string[] {
  const listed = products.map(product => product.sku);
  const sold = sales.map(sale => sale.sku);
  return difference(listed, sold);
}
