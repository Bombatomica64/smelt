import {
  accountsPerRegion, bestCustomers, lapsedEmails, openAccounts, pickingList, returningIds,
  salesByCustomer, splitActive, uniqueCustomers,
} from "./customers.ts";
import type { Account, Customer, Order, Product, ProductTotal, Region, Sale } from "./model.ts";
import {
  dropRedeliveries, largestFirst, priceOrders, salesByRegion, splitPaid, topProducts, totalRevenue,
  unsoldSkus,
} from "./sales.ts";

/** One month's exports. */
export interface Month {
  orders: Order[];
  products: Product[];
  customers: Customer[];
  /** Customers who bought in the previous month. */
  previousBuyers: number[];
}

export interface RegionTotal {
  region: string;
  sales: number;
  revenueCents: number;
}

export interface Report {
  revenueCents: number;
  openOrders: number;
  regions: RegionTotal[];
  largestSales: Sale[];
  topProducts: ProductTotal[];
  unsoldSkus: string[];
  bestCustomers: Account[];
  accountsPerRegion: Record<Region, number>;
  dormant: number;
  returning: number;
  lapsedEmails: string[];
  firstPicks: number[];
}

export function buildReport(month: Month): Report {
  const [paid, open] = splitPaid(dropRedeliveries(month.orders));
  const sales = priceOrders(paid, month.products);
  const regions = Object.entries(salesByRegion(sales)).map(([region, lines]) => ({
    region,
    sales: lines.length,
    revenueCents: totalRevenue(lines),
  }));

  const customers = uniqueCustomers(month.customers);
  const accounts = openAccounts(customers, salesByCustomer(sales));
  const [active, dormant] = splitActive(accounts);
  const buyers = active.map(account => account.customerId);

  return {
    revenueCents: totalRevenue(sales),
    openOrders: open.length,
    regions,
    largestSales: largestFirst(sales).slice(0, 10),
    topProducts: topProducts(sales, 10),
    unsoldSkus: unsoldSkus(month.products, sales),
    bestCustomers: bestCustomers(active).slice(0, 10),
    accountsPerRegion: accountsPerRegion(active),
    dormant: dormant.length,
    returning: returningIds(month.previousBuyers, buyers).length,
    lapsedEmails: lapsedEmails(customers, month.previousBuyers, buyers),
    firstPicks: pickingList(sales).slice(0, 25).map(sale => sale.orderId),
  };
}
