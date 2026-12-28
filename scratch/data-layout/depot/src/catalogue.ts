import type { Item, Zone } from './model.ts';
import { Random } from './random.ts';

const zones: Zone[] = ['cold', 'dry', 'bulk', 'yard'];

export function catalogue(count: number, random: Random): Item[] {
  const items: Item[] = [];
  for (let id = 0; id < count; id++) {
    const reorderPoint = 10 + random.next(30);
    items.push({
      id,
      sku: `SKU-${id}`,
      name: `Article ${id % 700}`,
      zone: zones[random.next(4)]!,
      supplierId: random.next(60),
      unitCents: 50 + random.next(5000),
      onHand: reorderPoint + random.next(60),
      onOrder: 0,
      reorderPoint,
      reorderQuantity: 20 + random.next(80),
      soldToday: 0,
      soldTotal: 0,
      lastSaleDay: -1,
    });
  }
  return items;
}
