import type { Priced } from './pricing.ts';

interface Row { country: string; count: number; net: number; tax: number; labels: string[] }

function rowFor(rows: Row[], country: string): Row {
  const found = rows.find((row) => row.country === country);
  if (found) return found;
  const made: Row = { country, count: 0, net: 0, tax: 0, labels: [] };
  rows.push(made);
  return made;
}
function add(row: Row, priced: Priced): void {
  row.count += 1;
  row.net += priced.net;
  row.tax += priced.tax;
  if (isNotable(priced.label)) row.labels.push(priced.label);
}
function isNotable(label: string): boolean { return label.startsWith('big'); }
function pad(text: string, width: number): string { return text.length >= width ? text : text.padEnd(width, ' '); }
function money(value: number, currency: string): string { return `${value.toFixed(2)} ${currency}`; }
function line(row: Row, currency: string): string {
  return [pad(row.country, 4), pad(String(row.count), 6), pad(money(row.net, currency), 16), money(row.tax, currency)].join('|');
}
export function report(all: Priced[], currency: string): string {
  const rows: Row[] = [];
  for (const priced of all) add(rowFor(rows, priced.order.customer.country), priced);
  rows.sort((a, b) => (a.country < b.country ? -1 : 1));
  const out: string[] = [];
  for (const row of rows) {
    out.push(line(row, currency));
    for (const label of row.labels) out.push(`  ${label}`);
  }
  return out.join('\n');
}
