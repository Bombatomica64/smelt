export type Zone = 'cold' | 'dry' | 'bulk' | 'yard';
export type MovementKind = 'sale' | 'receipt' | 'loss';

/** One stocked article. Its counters change all day. */
export interface Item {
  id: number;
  sku: string;
  name: string;
  zone: Zone;
  supplierId: number;
  unitCents: number;
  onHand: number;
  onOrder: number;
  reorderPoint: number;
  reorderQuantity: number;
  soldToday: number;
  soldTotal: number;
  lastSaleDay: number;
}

/** What happened to an item. Never changed once written. */
export interface Movement {
  day: number;
  itemId: number;
  kind: MovementKind;
  quantity: number;
  cents: number;
}

export interface PurchaseLine { itemId: number; quantity: number; cents: number }

export interface PurchaseOrder {
  supplierId: number;
  day: number;
  dueDay: number;
  lines: PurchaseLine[];
  received: boolean;
}

export interface ZoneTotal { zone: Zone; items: number; units: number; valueCents: number }
