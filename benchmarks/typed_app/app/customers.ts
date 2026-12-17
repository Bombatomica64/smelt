import { countBy, difference, groupBy, intersection, keyBy, orderBy, partition, sortBy, sumBy, uniqBy } from "es-toolkit";
import type { Account, Customer, Region, Sale } from "./model.ts";

export interface CustomerReport {
  best: Account[];
  activePerRegion: Record<Region, number>;
  dormant: number;
  returning: number;
  lapsedEmails: string[];
  firstPicks: number[];
}

/** The CRM export repeats a customer per campaign; the first entry wins. */
export function uniqueCustomers(customers: Customer[]): Customer[] {
  return uniqBy(customers, customer => customer.email);
}

export function salesByCustomer(sales: Sale[]): Record<number, Sale[]> {
  return groupBy(sales, sale => sale.customerId);
}

export function spentBy(sales: Sale[]): number {
  return sumBy(sales, sale => sale.revenueCents);
}

export function openAccounts(customers: Customer[], purchases: Record<number, Sale[]>): Account[] {
  return customers.map(customer => {
    const sales = purchases[customer.id] ?? [];
    return {
      customerId: customer.id,
      name: customer.name,
      region: customer.region,
      orders: sales.length,
      spentCents: spentBy(sales),
    };
  });
}

export function splitActive(accounts: Account[]): [active: Account[], dormant: Account[]] {
  return partition(accounts, account => account.orders > 0);
}

export function bestCustomers(accounts: Account[]): Account[] {
  return orderBy(accounts, ["spentCents", "name"], ["desc", "asc"]);
}

/** Warehouse picking order. */
export function pickingList(sales: Sale[]): Sale[] {
  return sortBy(sales, ["category", sale => sale.sku, "orderId"]);
}

export function accountsPerRegion(accounts: Account[]): Record<Region, number> {
  return countBy(accounts, account => account.region);
}

/** Emails to write to: bought last month, nothing this month. */
export function lapsedEmails(customers: Customer[], before: number[], now: number[]): string[] {
  const byId = keyBy(customers, customer => customer.id);
  return difference(before, now).map(id => byId[id].email);
}

export function returningIds(before: number[], now: number[]): number[] {
  return intersection(before, now);
}

export function reportCustomers(entries: Customer[], sales: Sale[], previousBuyers: number[]): CustomerReport {
  const customers = uniqueCustomers(entries);
  const accounts = openAccounts(customers, salesByCustomer(sales));
  const [active, dormant] = splitActive(accounts);
  const buyers = active.map(account => account.customerId);
  return {
    best: bestCustomers(active).slice(0, 10),
    activePerRegion: accountsPerRegion(active),
    dormant: dormant.length,
    returning: returningIds(previousBuyers, buyers).length,
    lapsedEmails: lapsedEmails(customers, previousBuyers, buyers),
    firstPicks: pickingList(sales).slice(0, 25).map(sale => sale.orderId),
  };
}
