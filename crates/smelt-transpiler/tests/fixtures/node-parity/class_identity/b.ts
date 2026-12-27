export class Order {
  constructor(public name: string) {}
  who(): string { return "b" + this.name; }
  toString(): string { return `<${this.constructor.name} ${this.name}>`; }
}
export class Rush extends Order { extra = 1; }
export const isOrder = (value: unknown): value is Order => value instanceof Order;
export class Bad extends Error {
  constructor(public why: string) { super("b " + why); this.name = "Bad"; }
}
export class Plain extends Error {}
