import type { Month } from "../app/month.ts";
import type { Order, Sale } from "../app/model.ts";
import {
  dropRedeliveries, largestFirst, priceOrders, reportSales, salesByRegion, splitPaid, topProducts,
  totalRevenue, unsoldSkus,
} from "../app/sales.ts";
import { sampleMonth } from "../data.ts";

/** The input of every stage, computed once by the stages before it. */
export interface Inputs {
  month: Month;
  orders: Order[];
  paid: Order[];
  sales: Sale[];
}

export function prepare(): Inputs {
  const month = sampleMonth();
  const orders = dropRedeliveries(month.orders);
  const [paid] = splitPaid(orders);
  return { month, orders, paid, sales: priceOrders(paid, month.products) };
}

/** Run one stage. The number is a cheap read of the result, so no engine can skip the call. */
export function runStage(stage: string, input: Inputs): number {
  switch (stage) {
    case "uniqueBy": return dropRedeliveries(input.month.orders).length;
    case "partition": return splitPaid(input.orders)[0].length;
    case "indexBy": return priceOrders(input.paid, input.month.products).length;
    case "sumBy": return totalRevenue(input.sales);
    case "groupBy": return salesByRegion(input.sales).north?.length ?? 0;
    case "sortBy": return largestFirst(input.sales)[0].orderId;
    case "difference": return unsoldSkus(input.month.products, input.sales).length;
    case "pipe": return topProducts(input.sales, 10)[0].units;
    case "total": return reportSales(input.month.orders, input.month.products)[0].length;
    default: throw new Error(`unknown stage ${stage}`);
  }
}

/** A stage's whole output, for the comparison between engines. */
export function showStage(stage: string, input: Inputs): string {
  switch (stage) {
    case "uniqueBy": return JSON.stringify(dropRedeliveries(input.month.orders));
    case "partition": return JSON.stringify(splitPaid(input.orders));
    case "indexBy": return JSON.stringify(priceOrders(input.paid, input.month.products));
    case "sumBy": return JSON.stringify(totalRevenue(input.sales));
    case "groupBy": return JSON.stringify(salesByRegion(input.sales));
    case "sortBy": return JSON.stringify(largestFirst(input.sales));
    case "difference": return JSON.stringify(unsoldSkus(input.month.products, input.sales));
    case "pipe": return JSON.stringify(topProducts(input.sales, 10));
    case "total": return JSON.stringify(reportSales(input.month.orders, input.month.products));
    default: throw new Error(`unknown stage ${stage}`);
  }
}
