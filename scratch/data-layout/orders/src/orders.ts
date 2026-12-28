// A delivery can be retried with the same event ID. A new event ID denotes
// a new attempt, even if the order has already advanced to another state.
export type OrderEvent =
  | { kind: "placed"; eventId: number; orderId: number; customer: string; cents: number }
  | { kind: "paid"; eventId: number; orderId: number; cents: number }
  | { kind: "shipped"; eventId: number; orderId: number; tracking: string }
  | { kind: "cancelled"; eventId: number; orderId: number };

interface Order {
  customer: string;
  cents: number;
  status: "pending" | "paid" | "shipped" | "cancelled";
}

export interface Notice {
  customer: string;
  orderId: number;
  tracking: string;
}

export interface Report {
  orders: number;
  paidCents: number;
  shipped: number;
  cancelled: number;
  duplicates: number;
  rejected: number;
}

export function replay(events: readonly OrderEvent[], notify: (notice: Notice) => void): Report {
  const seen = new Set<number>();
  const orders = new Map<number, Order>();
  let paidCents = 0;
  let shipped = 0;
  let cancelled = 0;
  let duplicates = 0;
  let rejected = 0;

  for (const event of events) {
    if (seen.has(event.eventId)) {
      duplicates++;
      continue;
    }
    seen.add(event.eventId);
    const id = event.orderId;
    const order = orders.get(id);
    if (event.kind === "placed") {
      if (order !== undefined || event.cents <= 0) {
        rejected++;
        continue;
      }
      orders.set(id, { customer: event.customer, cents: event.cents, status: "pending" });
    } else if (order === undefined) {
      rejected++;
    } else if (event.kind === "paid" && order.status === "pending" && event.cents === order.cents) {
      order.status = "paid";
      paidCents += event.cents;
    } else if (event.kind === "shipped" && order.status === "paid") {
      order.status = "shipped";
      shipped++;
      notify({ customer: order.customer, orderId: id, tracking: event.tracking });
    } else if (event.kind === "cancelled" && order.status === "pending") {
      order.status = "cancelled";
      cancelled++;
    } else {
      rejected++;
    }
  }
  return { orders: orders.size, paidCents, shipped, cancelled, duplicates, rejected };
}
