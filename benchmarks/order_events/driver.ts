import { replay, type Notice, type OrderEvent, type Report } from "../../examples/typescript/order_events/src/orders.ts";

interface Delivery {
  report: Report;
  notices: Notice[];
}

function deliver(events: readonly OrderEvent[]): Delivery {
  const notices: Notice[] = [];
  const report = replay(events, notice => { notices.push(notice); });
  return { report, notices };
}

function batch(input: string, events: readonly OrderEvent[], json: boolean): number {
  if (json) {
    return JSON.stringify(deliver(JSON.parse(input) as OrderEvent[])).length;
  }
  const output = deliver(events);
  return output.report.paidCents + output.report.rejected + output.notices.length;
}

function measure(input: string, events: readonly OrderEvent[], json: boolean, duration: number): void {
  let checksum = 0;
  let iterations = 0;
  const start = Date.now();
  while (Date.now() - start < duration) {
    checksum += batch(input, events, json);
    iterations++;
  }
  const elapsed = Date.now() - start;
  console.log(JSON.stringify({ checksum, iterations, elapsed }));
}

const input = process.env.ORDER_EVENTS ?? "[]";
const events = JSON.parse(input) as OrderEvent[];
const json = process.env.MODE === "json";
console.log(JSON.stringify(deliver(events)));
measure(input, events, json, 300);
measure(input, events, json, 1200);
