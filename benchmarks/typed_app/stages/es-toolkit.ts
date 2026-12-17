import {
  accountsPerRegion, bestCustomers, lapsedEmails, openAccounts, pickingList, reportCustomers,
  returningIds, salesByCustomer, spentBy, splitActive, uniqueCustomers,
} from "../app/customers.ts";
import type { Account, Customer, Sale } from "../app/model.ts";
import type { Month } from "../app/month.ts";
import { sampleMonth, sampleSales } from "../data.ts";

/** The input of every stage, computed once by the stages before it. */
export interface Inputs {
  month: Month;
  sales: Sale[];
  customers: Customer[];
  purchases: Record<number, Sale[]>;
  accounts: Account[];
  buyers: number[];
}

export function prepare(): Inputs {
  const month = sampleMonth();
  const sales = sampleSales(month);
  const customers = uniqueCustomers(month.customers);
  const purchases = salesByCustomer(sales);
  const accounts = openAccounts(customers, purchases);
  const buyers = splitActive(accounts)[0].map(account => account.customerId);
  return { month, sales, customers, purchases, accounts, buyers };
}

/** Run one stage. The number is a cheap read of the result, so no engine can skip the call. */
export function runStage(stage: string, input: Inputs): number {
  switch (stage) {
    case "uniqBy": return uniqueCustomers(input.month.customers).length;
    case "groupBy": return salesByCustomer(input.sales)[1].length;
    case "sumBy": return spentBy(input.sales);
    case "sumBy-small": return openAccounts(input.customers, input.purchases).length;
    case "partition": return splitActive(input.accounts)[0].length;
    case "orderBy": return bestCustomers(input.accounts)[0].customerId;
    case "sortBy": return pickingList(input.sales)[0].orderId;
    case "countBy": return accountsPerRegion(input.accounts).north;
    case "keyBy+difference": return lapsedEmails(input.customers, input.month.previousBuyers, input.buyers).length;
    case "intersection": return returningIds(input.month.previousBuyers, input.buyers).length;
    case "total": return reportCustomers(input.month.customers, input.sales, input.month.previousBuyers).dormant;
    default: throw new Error(`unknown stage ${stage}`);
  }
}

/** A stage's whole output, for the comparison between engines. */
export function showStage(stage: string, input: Inputs): string {
  switch (stage) {
    case "uniqBy": return JSON.stringify(uniqueCustomers(input.month.customers));
    case "groupBy": return JSON.stringify(salesByCustomer(input.sales));
    case "sumBy": return JSON.stringify(spentBy(input.sales));
    case "sumBy-small": return JSON.stringify(openAccounts(input.customers, input.purchases));
    case "partition": return JSON.stringify(splitActive(input.accounts));
    case "orderBy": return JSON.stringify(bestCustomers(input.accounts));
    case "sortBy": return JSON.stringify(pickingList(input.sales));
    case "countBy": return JSON.stringify(accountsPerRegion(input.accounts));
    case "keyBy+difference": return JSON.stringify(lapsedEmails(input.customers, input.month.previousBuyers, input.buyers));
    case "intersection": return JSON.stringify(returningIds(input.month.previousBuyers, input.buyers));
    case "total": return JSON.stringify(reportCustomers(input.month.customers, input.sales, input.month.previousBuyers));
    default: throw new Error(`unknown stage ${stage}`);
  }
}
