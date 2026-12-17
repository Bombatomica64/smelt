import {
  accountsPerRegion, bestCustomers, lapsedEmails, openAccounts, pickingList, returningIds,
  salesByCustomer, spentBy, splitActive, uniqueCustomers,
} from "./app/customers.ts";
import type { Account, Customer, Order, Product, Sale } from "./app/model.ts";
import { buildReport, type Month } from "./app/report.ts";
import {
  dropRedeliveries, largestFirst, priceOrders, salesByRegion, splitPaid, topProducts, totalRevenue,
  unsoldSkus,
} from "./app/sales.ts";
import { sampleMonth } from "./data.ts";

/** The input of every stage, computed once by the stages before it. */
export interface Inputs {
  month: Month;
  orders: Order[];
  paid: Order[];
  sales: Sale[];
  products: Product[];
  customers: Customer[];
  purchases: Record<number, Sale[]>;
  accounts: Account[];
  before: number[];
  now: number[];
}

export function prepare(): Inputs {
  const month = sampleMonth();
  const orders = dropRedeliveries(month.orders);
  const [paid] = splitPaid(orders);
  const sales = priceOrders(paid, month.products);
  const customers = uniqueCustomers(month.customers);
  const purchases = salesByCustomer(sales);
  const accounts = openAccounts(customers, purchases);
  const now = splitActive(accounts)[0].map(account => account.customerId);
  return {
    month, orders, paid, sales, products: month.products, customers, purchases, accounts,
    before: month.previousBuyers, now,
  };
}

/** Run one stage. The number is a cheap read of the result, so no engine can skip the call. */
export function runStage(stage: string, input: Inputs): number {
  switch (stage) {
    case "remeda/uniqueBy": return dropRedeliveries(input.month.orders).length;
    case "remeda/partition": return splitPaid(input.orders)[0].length;
    case "remeda/indexBy": return priceOrders(input.paid, input.products).length;
    case "remeda/sumBy": return totalRevenue(input.sales);
    case "remeda/groupBy": return salesByRegion(input.sales).north?.length ?? 0;
    case "remeda/sortBy": return largestFirst(input.sales)[0].orderId;
    case "remeda/difference": return unsoldSkus(input.products, input.sales).length;
    case "remeda/pipe": return topProducts(input.sales, 10)[0].units;
    case "es-toolkit/uniqBy": return uniqueCustomers(input.month.customers).length;
    case "es-toolkit/groupBy": return salesByCustomer(input.sales)[1].length;
    case "es-toolkit/sumBy": return spentBy(input.sales);
    case "es-toolkit/sumBy-small": return openAccounts(input.customers, input.purchases).length;
    case "es-toolkit/partition": return splitActive(input.accounts)[0].length;
    case "es-toolkit/orderBy": return bestCustomers(input.accounts)[0].customerId;
    case "es-toolkit/sortBy": return pickingList(input.sales)[0].orderId;
    case "es-toolkit/countBy": return accountsPerRegion(input.accounts).north;
    case "es-toolkit/difference": return lapsedEmails(input.customers, input.before, input.now).length;
    case "es-toolkit/intersection": return returningIds(input.before, input.now).length;
    case "total": return buildReport(input.month).revenueCents;
    default: throw new Error(`unknown stage ${stage}`);
  }
}

/** The whole output of a stage, for the comparison between engines. */
export function showStage(stage: string, input: Inputs): string {
  switch (stage) {
    case "remeda/uniqueBy": return JSON.stringify(dropRedeliveries(input.month.orders));
    case "remeda/partition": return JSON.stringify(splitPaid(input.orders));
    case "remeda/indexBy": return JSON.stringify(priceOrders(input.paid, input.products));
    case "remeda/sumBy": return JSON.stringify(totalRevenue(input.sales));
    case "remeda/groupBy": return JSON.stringify(salesByRegion(input.sales));
    case "remeda/sortBy": return JSON.stringify(largestFirst(input.sales));
    case "remeda/difference": return JSON.stringify(unsoldSkus(input.products, input.sales));
    case "remeda/pipe": return JSON.stringify(topProducts(input.sales, 10));
    case "es-toolkit/uniqBy": return JSON.stringify(uniqueCustomers(input.month.customers));
    case "es-toolkit/groupBy": return JSON.stringify(salesByCustomer(input.sales));
    case "es-toolkit/sumBy": return JSON.stringify(spentBy(input.sales));
    case "es-toolkit/sumBy-small": return JSON.stringify(openAccounts(input.customers, input.purchases));
    case "es-toolkit/partition": return JSON.stringify(splitActive(input.accounts));
    case "es-toolkit/orderBy": return JSON.stringify(bestCustomers(input.accounts));
    case "es-toolkit/sortBy": return JSON.stringify(pickingList(input.sales));
    case "es-toolkit/countBy": return JSON.stringify(accountsPerRegion(input.accounts));
    case "es-toolkit/difference": return JSON.stringify(lapsedEmails(input.customers, input.before, input.now));
    case "es-toolkit/intersection": return JSON.stringify(returningIds(input.before, input.now));
    case "total": return JSON.stringify(buildReport(input.month));
    default: throw new Error(`unknown stage ${stage}`);
  }
}
