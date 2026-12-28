import { parseOrders, type Order } from './orders.ts';
import { priceOrder, type Priced } from './pricing.ts';
import { emptyStock, reserve, type Stock } from './stock.ts';
import { report } from './report.ts';

function feed(round: number): string {
  const lines: string[] = [];
  for (let i = 0; i < 300; i++) {
    const kind = i % 3 === 0 ? 'book' : i % 3 === 1 ? 'pen' : 'lamp';
    lines.push(`o${round}-${i};customer ${i % 40};${i % 2 ? 'IT' : 'DE'};${kind}:${(i % 5) + 1},cable:${(i % 3) + 1}`);
  }
  return lines.join('\n');
}

let total = 0;
for (let round = 0; round < 60; round++) {
  const orders: Order[] = parseOrders(feed(round));
  const stock: Stock = emptyStock(['book', 'pen', 'lamp', 'cable'], 400);
  const priced: Priced[] = [];
  for (const order of orders) {
    if (!reserve(stock, order)) continue;
    priced.push(priceOrder(order));
  }
  const text = report(priced, 'EUR');
  total += text.length + priced.length;
}
console.log(total);
