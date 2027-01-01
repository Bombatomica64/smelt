// Order handling of a small distributor: customers, stock in several depots, orders that go through states, invoices.
type Status = 'new' | 'reserved' | 'shipped' | 'paid' | 'cancelled';

class StockLine {
  reserved = 0;
  constructor(readonly sku: string, public onHand: number, readonly unitCents: number) {}
  get free(): number { return this.onHand - this.reserved; }
  reserve(quantity: number): boolean {
    if (this.free < quantity) return false;
    this.reserved += quantity;
    return true;
  }
  release(quantity: number): void { this.reserved -= quantity; }
  ship(quantity: number): void {
    this.reserved -= quantity;
    this.onHand -= quantity;
  }
}

class Depot {
  private stock = new Map<string, StockLine>();
  moves = 0;
  constructor(readonly name: string, readonly city: string) {}
  add(line: StockLine): void { this.stock.set(line.sku, line); }
  find(sku: string): StockLine | undefined { return this.stock.get(sku); }
  refill(level: number): number {
    let added = 0;
    for (const line of this.stock.values()) {
      if (line.onHand < level) {
        added += level - line.onHand;
        line.onHand = level;
        this.moves++;
      }
    }
    return added;
  }
}

interface OrderLine { sku: string; quantity: number; unitCents: number }

class Order {
  status: Status = 'new';
  depot: Depot | null = null;
  lines: OrderLine[] = [];
  constructor(readonly id: number, readonly customer: Customer, readonly day: number) {}
  addLine(sku: string, quantity: number, unitCents: number): void {
    const same = this.lines.find((line) => line.sku === sku);
    if (same !== undefined) same.quantity += quantity;
    else this.lines.push({ sku, quantity, unitCents });
  }
  total(): number {
    let cents = 0;
    for (const line of this.lines) cents += line.quantity * line.unitCents;
    return Math.round(cents * (1 - this.customer.discount()));
  }
}

class Customer {
  balance = 0;
  orders: Order[] = [];
  constructor(readonly id: string, readonly name: string, readonly city: string) {}
  discount(): number { return this.orders.length > 40 ? 0.1 : this.orders.length > 15 ? 0.05 : 0; }
  charge(cents: number): void { this.balance += cents; }
}

interface Invoice { number: string; customerId: string; cents: number; text: string }

class Shop {
  private customers = new Map<string, Customer>();
  private open: Order[] = [];
  readonly invoices: Invoice[] = [];
  readonly counts = new Map<Status, number>();
  private nextOrder = 1;
  constructor(private readonly depots: Depot[]) {}

  register(customer: Customer): void { this.customers.set(customer.id, customer); }

  order(customerId: string, day: number, wanted: { sku: string; quantity: number }[]): Order | null {
    const customer = this.customers.get(customerId);
    if (customer === undefined) return null;
    const order = new Order(this.nextOrder++, customer, day);
    for (const { sku, quantity } of wanted) {
      const line = this.depots[0]!.find(sku);
      if (line !== undefined) order.addLine(sku, quantity, line.unitCents);
    }
    customer.orders.push(order);
    this.open.push(order);
    this.count('new');
    return order;
  }

  reserveAll(): void {
    for (const order of this.open) {
      if (order.status !== 'new') continue;
      const near = this.depots.filter((depot) => depot.city === order.customer.city);
      const depot = [...near, ...this.depots].find((candidate) => this.tryReserve(order, candidate));
      if (depot === undefined) {
        order.status = 'cancelled';
        this.count('cancelled');
      } else {
        order.depot = depot;
        order.status = 'reserved';
        this.count('reserved');
      }
    }
  }

  private tryReserve(order: Order, depot: Depot): boolean {
    for (let i = 0; i < order.lines.length; i++) {
      const { sku, quantity } = order.lines[i]!;
      const stock = depot.find(sku);
      if (stock === undefined || !stock.reserve(quantity)) {
        for (let j = 0; j < i; j++) {
          const done = order.lines[j]!;
          depot.find(done.sku)?.release(done.quantity);
        }
        return false;
      }
    }
    return true;
  }

  ship(day: number): void {
    for (const order of this.open) {
      if (order.status !== 'reserved' || order.day >= day || order.depot === null) continue;
      for (const line of order.lines) order.depot.find(line.sku)?.ship(line.quantity);
      order.status = 'shipped';
      this.count('shipped');
      const cents = order.total();
      order.customer.charge(cents);
      this.invoices.push({
        number: `INV-${String(order.id).padStart(6, '0')}`,
        customerId: order.customer.id,
        cents,
        text: order.lines.map((line) => `${line.quantity} x ${line.sku}`).join(', '),
      });
    }
    this.open = this.open.filter((order) => order.status === 'reserved' || order.status === 'new');
  }

  private count(status: Status): void { this.counts.set(status, (this.counts.get(status) ?? 0) + 1); }

  best(limit: number): string[] {
    return [...this.customers.values()]
      .sort((a, b) => b.balance - a.balance || (a.id < b.id ? -1 : 1))
      .slice(0, limit)
      .map((customer) => `${customer.name} (${customer.city}): ${(customer.balance / 100).toFixed(2)}`);
  }
}

let seed = 20270101;
function random(limit: number): number {
  seed = (seed * 48271) % 2147483647;
  return seed % limit;
}

const cities = ['Torino', 'Milano', 'Bari', 'Roma', 'Padova'];
const skus: string[] = [];
for (let i = 0; i < 400; i++) skus.push(`SKU-${String(i * 7).padStart(5, '0')}`);
const depots = cities.slice(0, 3).map((city) => new Depot(`Depot ${city}`, city));
for (const depot of depots) for (const sku of skus) depot.add(new StockLine(sku, 50 + random(100), 100 + random(9000)));
const shop = new Shop(depots);
for (let i = 0; i < 1500; i++) shop.register(new Customer(`C${i}`, `Customer ${i}`, cities[i % cities.length]!));

let refilled = 0;
for (let day = 0; day < 60; day++) {
  for (let i = 0; i < 2000; i++) {
    const wanted: { sku: string; quantity: number }[] = [];
    const lines = 1 + random(6);
    for (let n = 0; n < lines; n++) wanted.push({ sku: skus[random(skus.length)]!, quantity: 1 + random(3) });
    shop.order(`C${random(1510)}`, day, wanted);
  }
  shop.reserveAll();
  shop.ship(day);
  for (const depot of depots) refilled += depot.refill(120);
}
console.log([...shop.counts].map(([status, count]) => `${status}=${count}`).join(' '));
console.log(refilled, depots.map((depot) => depot.moves).join('/'));
console.log(shop.invoices.length, shop.invoices.reduce((sum, invoice) => sum + invoice.cents, 0));
console.log(shop.invoices[1234]!.number, shop.invoices[1234]!.text);
for (const line of shop.best(5)) console.log(line);
