export class Order {
  constructor(public id: number) {}
  who(): string { return "a" + this.id; }
}
export class Rush extends Order {
  constructor(id: number, public fast: boolean) { super(id); }
}
export const isOrder = (value: unknown): value is Order => value instanceof Order;
export class Bad extends Error {
  constructor(public code: number) { super("a " + code); this.name = "Bad"; }
}
export class Plain extends Error {}
export class Map { constructor(public label: string) {} }
