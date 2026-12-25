// Stores proven in range into a list that a slot of `unknown` elements holds
// too: it is one array in JavaScript, so either name shows the other's stores.
class Holder {
  items: unknown[];
  constructor(items: unknown[]) {
    this.items = items;
  }
  text(): string {
    return `${this.items.length}:${this.items.join(",")}`;
  }
}

function double(xs: number[]): string {
  const holder = new Holder(xs);
  const before = holder.text();
  for (let i = 0; i < xs.length; i++) xs[i] = xs[i] * 2;
  return `${before} ${holder.text()}`;
}

// The store reads what the other name wrote just before it.
function turns(xs: string[]): string {
  const holder = new Holder(xs);
  for (let i = 0; i < xs.length; i++) {
    holder.items[0] = `h${i}`;
    xs[i] = `${xs[0]}+${i}`;
  }
  return `${holder.text()} ${xs.join(",")}`;
}

function made(n: number): string {
  const xs = new Array<number>(n);
  const holder = new Holder(xs);
  for (let i = n - 1; i >= 0; i--) xs[i] = i;
  holder.items.push(9);
  return `${holder.text()} ${xs.length}`;
}

console.log(double([1, 2, 3]), double([]));
console.log(turns(["a", "b", "c"]));
console.log(made(3), made(0));
