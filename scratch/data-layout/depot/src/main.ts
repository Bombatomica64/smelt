import type { Movement, PurchaseOrder } from './model.ts';
import { catalogue } from './catalogue.ts';
import { bestSellers, centsOf, countBelowReorder, slowMovers, stockValue, unitsSold, zoneTotals } from './figures.ts';
import { Random } from './random.ts';
import { closeDay, receive, reorder, trade } from './trading.ts';

const random = new Random(20261228);
const items = catalogue(20000, random);
const orders: PurchaseOrder[] = [];
const history: Movement[] = [];

for (let day = 0; day < 30; day++) {
  for (const movement of receive(items, orders, day)) history.push(movement);
  for (const movement of trade(items, day, 6000, random)) history.push(movement);
  const sold = closeDay(items);
  for (const order of reorder(items, day)) orders.push(order);
  console.log(`day ${day}: sold ${sold}, value ${stockValue(items)}, low ${countBelowReorder(items)}, slow ${slowMovers(items, day)}`);
  console.log(`  revenue ${centsOf(history, 'sale')}, losses ${centsOf(history, 'loss')}, bought ${centsOf(history, 'receipt')}, units ${unitsSold(history)}`);
}
for (const total of zoneTotals(items)) console.log(`${total.zone}: ${total.items} items, ${total.units} units, ${total.valueCents}`);
for (const line of bestSellers(items, 10)) console.log(line);
