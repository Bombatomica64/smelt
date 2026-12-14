import assert from "node:assert/strict";
import test from "node:test";
import { replay } from "../src/orders.ts";

const placed = { kind: "placed", orderId: 7, eventId: 1, customer: "Mira", cents: 800 };
const paid = { kind: "paid", orderId: 7, eventId: 2, cents: 800 };
const shipped = { kind: "shipped", orderId: 7, eventId: 3, tracking: "PKG-7" };
const cancelled = { kind: "cancelled", orderId: 7, eventId: 4 };
const empty = { orders: 0, paidCents: 0, shipped: 0, cancelled: 0, duplicates: 0, rejected: 0 };

function project(events) {
  const notices = [];
  const report = replay(events, notice => notices.push(notice));
  return { notices, report };
}

test("replaying an empty log starts with fresh state", () => {
  assert.deepEqual(project([]), { notices: [], report: empty });
});

test("retries are distinct from new attempts after dispatch", () => {
  const events = [placed, paid, paid, shipped, shipped, { ...shipped, eventId: 5 }, cancelled];
  const expected = {
    notices: [{ customer: "Mira", orderId: 7, tracking: "PKG-7" }],
    report: { ...empty, orders: 1, paidCents: 800, shipped: 1, duplicates: 2, rejected: 2 },
  };
  assert.deepEqual(project(events), expected);
  assert.deepEqual(project(events), expected);
});

test("a rejected ID stays consumed even if the order later appears", () => {
  const events = [paid, placed, paid, { ...paid, eventId: 5, cents: 1 }, shipped, cancelled];
  assert.deepEqual(project(events), {
    notices: [],
    report: { ...empty, orders: 1, cancelled: 1, duplicates: 1, rejected: 3 },
  });
});

test("a second placement cannot overwrite an existing order", () => {
  const events = [placed, { ...placed, eventId: 8, cents: 1 }, paid, cancelled];
  assert.deepEqual(project(events), {
    notices: [],
    report: { ...empty, orders: 1, paidCents: 800, rejected: 2 },
  });
});
