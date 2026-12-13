import { replay, type OrderEvent } from "./orders.ts";

const sample: OrderEvent[] = [
  { kind: "placed", eventId: 1, orderId: 42, customer: "Mira", cents: 2450 },
  { kind: "placed", eventId: 2, orderId: 73, customer: "Jo", cents: 800 },
  { kind: "paid", eventId: 3, orderId: 42, cents: 2400 },
  { kind: "paid", eventId: 4, orderId: 42, cents: 2450 },
  { kind: "cancelled", eventId: 5, orderId: 73 },
  { kind: "shipped", eventId: 6, orderId: 42, tracking: "PKG-9" },
  { kind: "shipped", eventId: 6, orderId: 42, tracking: "PKG-9" },
];
// A trusted producer supplies a JSON batch. The sample is useful for a local run.
const input = process.env.ORDER_EVENTS;
const events = input === undefined ? sample : JSON.parse(input) as OrderEvent[];
const report = replay(events, notice => console.log(JSON.stringify(notice)));
console.log(JSON.stringify(report));
