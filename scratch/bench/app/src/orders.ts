export interface Line { sku: string; count: number }
export interface Customer { name: string; country: string }
export interface Order { id: string; customer: Customer; lines: Line[] }

function parseLine(text: string): Line {
  const [sku, count] = text.split(':');
  return { sku: normalize(sku!), count: Number(count) };
}
function normalize(text: string): string {
  const trimmed = text.trim();
  return isBlank(trimmed) ? 'unknown' : trimmed.toLowerCase();
}
export function isBlank(text: string): boolean { return text.length === 0; }

export function parseOrder(row: string): Order | null {
  const fields = row.split(';');
  if (fields.length < 4) return null;
  const id = fields[0]!;
  const customer: Customer = { name: fields[1]!, country: fields[2]! };
  const lines = fields[3]!.split(',').map((part) => parseLine(part));
  if (!isValid(id, customer, lines)) return null;
  return { id, customer, lines };
}
function isValid(id: string, customer: Customer, lines: Line[]): boolean {
  return !isBlank(id) && !isBlank(customer.name) && lines.length > 0 && countItems(lines) > 0;
}
export function countItems(lines: Line[]): number {
  let count = 0;
  for (const line of lines) count += line.count;
  return count;
}
export function parseOrders(text: string): Order[] {
  const orders: Order[] = [];
  for (const row of text.split('\n')) {
    const order = parseOrder(row);
    if (order !== null) orders.push(order);
  }
  return orders;
}
