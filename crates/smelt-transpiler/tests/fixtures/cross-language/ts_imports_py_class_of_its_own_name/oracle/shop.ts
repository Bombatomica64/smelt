export class Order {
  ref: string;
  constructor(ref: string) { this.ref = ref; }
  label(): string { return "py " + this.ref; }
}
export function make(ref: string): Order { return new Order(ref); }
