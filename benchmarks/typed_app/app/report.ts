import { reportCustomers, type CustomerReport } from "./customers.ts";
import type { Month } from "./month.ts";
import { reportSales, type SalesReport } from "./sales.ts";

export interface MonthReport {
  sales: SalesReport;
  customers: CustomerReport;
}

/** The whole application: the sales found with remeda feed the es-toolkit half. */
export function reportMonth(month: Month): MonthReport {
  const [sales, report] = reportSales(month.orders, month.products);
  return { sales: report, customers: reportCustomers(month.customers, sales, month.previousBuyers) };
}
