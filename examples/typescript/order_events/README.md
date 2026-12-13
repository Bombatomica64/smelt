# Order events

Replay a delivery log to rebuild an in-memory order book. Each successful
shipment calls a subscriber that writes a notice to stdout. The last line is
the batch report. There is no database, broker or network dependency.

Run from this directory with Node 24 or a built Smelt compiler.

```sh
node src/main.ts
node --test test/orders.test.mjs
smelt build
(cd dist-smelt && corgi run --release)
```

With no input, the example places two orders, corrects a payment, cancels
one order and redelivers a shipment. It prints

```jsonl
{"customer":"Mira","orderId":42,"tracking":"PKG-9"}
{"orders":2,"paidCents":2450,"shipped":1,"cancelled":1,"duplicates":1,"rejected":1}
```

Pass a small JSON array through `ORDER_EVENTS` to replay a different batch.

```sh
ORDER_EVENTS='[{"kind":"placed","eventId":1,"orderId":7,"customer":"Jo","cents":900},{"kind":"cancelled","eventId":2,"orderId":7}]' node src/main.ts
```

The [event schema](src/orders.ts) assumes a trusted producer. Use positive
integer IDs, amounts in integer cents and totals within JavaScript's safe
integer range. The input type assertion does no runtime schema validation.
The environment limits batch size. A new process starts with empty state.

- The first delivery of an event ID consumes it, including a rejected attempt.
  An identical ID on any later delivery counts as a duplicate.
- Placement requires a new order and a positive amount. A pending order
  can be paid in full or cancelled. A paid order can ship once.
- A failed attempt can be corrected with a new event ID. The replay never
  buffers a premature event for a later retry.

The [benchmark](../../../benchmarks/order_events/README.md) compares replay
and JSON processing against Bun standalone, Node and handwritten Rust.
