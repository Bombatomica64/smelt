import { countItems, type Customer, type Line, type Order } from './orders.ts';

export interface Priced { order: Order; net: number; tax: number; label: string }

function unitPrice(sku: string): number {
  switch (sku) {
    case 'book': return 12.5;
    case 'pen': return 1.2;
    case 'lamp': return 38;
    default: return 5;
  }
}
function discount(lines: Line[], customer: Customer): number {
  const many = countItems(lines) > 5 ? 0.1 : 0;
  return isLoyal(customer) ? many + 0.05 : many;
}
function isLoyal(customer: Customer): boolean { return customer.name.endsWith('7'); }
function taxRate(country: string): number { return country === 'IT' ? 0.22 : 0.19; }
function lineTotal(line: Line): number { return unitPrice(line.sku) * line.count; }

function net(order: Order): number {
  let sum = 0;
  for (const line of order.lines) sum += lineTotal(line);
  return sum * (1 - discount(order.lines, order.customer));
}
export function labelFor(order: Order, amount: number): string {
  const customer = order.customer;
  const prefix = amount > 100 ? 'big' : 'small';
  return `${prefix} ${order.id} ${customer.name} (${customer.country})`;
}
export function priceOrder(order: Order): Priced {
  const amount = net(order);
  const label = labelFor(order, amount);
  return { order, net: amount, tax: amount * taxRate(order.customer.country), label };
}
