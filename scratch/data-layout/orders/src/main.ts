import { replay, type Notice, type OrderEvent } from './orders.ts';

function batch(): OrderEvent[] {
  const events: OrderEvent[] = [];
  let eventId = 1;
  for (let id = 1; id <= 320; id++) {
    events.push({ kind: 'placed', eventId: eventId++, orderId: id, customer: `Customer ${id}`, cents: 100 + id });
    if (id % 5 !== 0) events.push({ kind: 'paid', eventId: eventId++, orderId: id, cents: 100 + id });
    else events.push({ kind: 'cancelled', eventId: eventId++, orderId: id });
    if (id % 5 < 3) events.push({ kind: 'shipped', eventId: eventId++, orderId: id, tracking: `PKG-${id}` });
    if (id % 10 === 0) events.push({ kind: 'cancelled', eventId: eventId - 1, orderId: id });
  }
  return events;
}

const events = batch();
let checksum = 0;
for (let round = 0; round < 1000; round++) {
  const notices: Notice[] = [];
  const report = replay(events, (notice) => { notices.push(notice); });
  checksum += report.paidCents + report.rejected + report.duplicates + notices.length;
}
console.log(checksum);
console.log(JSON.stringify(replay(events, () => {})));
