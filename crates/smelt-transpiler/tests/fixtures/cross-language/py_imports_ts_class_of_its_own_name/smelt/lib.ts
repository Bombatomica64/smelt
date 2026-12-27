export class Order {
  ref: string;
  constructor(ref: string) { this.ref = ref; }
  label(): string { return "ts " + this.ref; }
}
export function describe(o: Order): string { return o.label(); }
