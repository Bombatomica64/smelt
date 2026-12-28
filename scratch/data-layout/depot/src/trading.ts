import type { Item, Movement, PurchaseLine, PurchaseOrder } from './model.ts';
import { Random } from './random.ts';

function sell(item: Item, wanted: number, day: number): Movement | null {
  const quantity = Math.min(wanted, item.onHand);
  if (quantity === 0) return null;
  item.onHand -= quantity;
  item.soldToday += quantity;
  item.soldTotal += quantity;
  item.lastSaleDay = day;
  return { day, itemId: item.id, kind: 'sale', quantity, cents: quantity * item.unitCents };
}

export function trade(items: Item[], day: number, customers: number, random: Random): Movement[] {
  const movements: Movement[] = [];
  for (let i = 0; i < customers; i++) {
    const item = items[random.next(items.length)]!;
    const sale = sell(item, 1 + random.next(6), day);
    if (sale !== null) movements.push(sale);
    if (random.next(50) === 0 && item.onHand > 0) {
      item.onHand -= 1;
      movements.push({ day, itemId: item.id, kind: 'loss', quantity: 1, cents: item.unitCents });
    }
  }
  return movements;
}

export function closeDay(items: Item[]): number {
  let sold = 0;
  for (const item of items) {
    sold += item.soldToday;
    item.soldToday = 0;
  }
  return sold;
}

export function reorder(items: Item[], day: number): PurchaseOrder[] {
  const bySupplier = new Map<number, PurchaseLine[]>();
  for (const item of items) {
    if (item.onHand + item.onOrder >= item.reorderPoint) continue;
    const line: PurchaseLine = {
      itemId: item.id,
      quantity: item.reorderQuantity,
      cents: item.reorderQuantity * item.unitCents,
    };
    item.onOrder += line.quantity;
    const lines = bySupplier.get(item.supplierId);
    if (lines === undefined) bySupplier.set(item.supplierId, [line]);
    else lines.push(line);
  }
  const orders: PurchaseOrder[] = [];
  for (const [supplierId, lines] of bySupplier) {
    orders.push({ supplierId, day, dueDay: day + 1 + (supplierId % 4), lines, received: false });
  }
  return orders;
}

export function receive(items: Item[], orders: PurchaseOrder[], day: number): Movement[] {
  const movements: Movement[] = [];
  for (const order of orders) {
    if (order.received || order.dueDay > day) continue;
    order.received = true;
    for (const line of order.lines) {
      const item = items[line.itemId]!;
      item.onHand += line.quantity;
      item.onOrder -= line.quantity;
      movements.push({ day, itemId: item.id, kind: 'receipt', quantity: line.quantity, cents: line.cents });
    }
  }
  return movements;
}
