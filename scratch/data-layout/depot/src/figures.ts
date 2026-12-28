import type { Item, Movement, MovementKind, Zone, ZoneTotal } from './model.ts';

export function stockValue(items: Item[]): number {
  let cents = 0;
  for (const item of items) cents += item.onHand * item.unitCents;
  return cents;
}

export function countBelowReorder(items: Item[]): number {
  let count = 0;
  for (const item of items) if (item.onHand < item.reorderPoint) count++;
  return count;
}

export function slowMovers(items: Item[], day: number): number {
  return items.filter((item) => day - item.lastSaleDay > 5 && item.onHand > 0).length;
}

export function centsOf(movements: Movement[], kind: MovementKind): number {
  let cents = 0;
  for (const movement of movements) if (movement.kind === kind) cents += movement.cents;
  return cents;
}

export function unitsSold(movements: Movement[]): number {
  return movements.reduce((sum, movement) => movement.kind === 'sale' ? sum + movement.quantity : sum, 0);
}

export function zoneTotals(items: Item[]): ZoneTotal[] {
  const totals = new Map<Zone, ZoneTotal>();
  for (const item of items) {
    let total = totals.get(item.zone);
    if (total === undefined) {
      total = { zone: item.zone, items: 0, units: 0, valueCents: 0 };
      totals.set(item.zone, total);
    }
    total.items += 1;
    total.units += item.onHand;
    total.valueCents += item.onHand * item.unitCents;
  }
  return [...totals.values()].sort((a, b) => (a.zone < b.zone ? -1 : 1));
}

export function bestSellers(items: Item[], limit: number): string[] {
  return [...items]
    .sort((a, b) => b.soldTotal - a.soldTotal || a.id - b.id)
    .slice(0, limit)
    .map((item) => `${item.sku} ${item.name} ${item.soldTotal}`);
}
