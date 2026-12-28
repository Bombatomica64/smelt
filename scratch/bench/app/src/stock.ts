import type { Line, Order } from './orders.ts';

export type Stock = Map<string, number>;

export function emptyStock(skus: string[], each: number): Stock {
  const stock: Stock = new Map();
  for (const sku of skus) stock.set(sku, each);
  return stock;
}
function available(stock: Stock, sku: string): number { return stock.get(sku) ?? 0; }
function canServe(stock: Stock, lines: Line[]): boolean {
  return lines.every((line) => available(stock, line.sku) >= line.count);
}
function take(stock: Stock, line: Line): void {
  const sku = line.sku;
  stock.set(sku, available(stock, sku) - line.count);
}
export function reserve(stock: Stock, order: Order): boolean {
  if (!canServe(stock, order.lines)) return false;
  for (const line of order.lines) take(stock, line);
  return true;
}
