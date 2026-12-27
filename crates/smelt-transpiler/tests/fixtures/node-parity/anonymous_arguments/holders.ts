export class Holder<T = string> {
  constructor(public value: T) {}
  swap(next: T): T {
    const before = this.value;
    this.value = next;
    return before;
  }
}
export interface Named<T = number> { name: string; value: T }

export const counted = (): Holder<{ n: number }>[] => [new Holder({ n: 1 }), new Holder({ n: 2 })];
export function visit(holders: Holder<{ n: number }>[], visitor: (holder: Holder<{ n: number }>) => number): number[] {
  return holders.map(visitor);
}
export function name(visitor: (named: Named<{ first: string; last: string }>) => string): string {
  return visitor({ name: "n", value: { first: "a", last: "b" } });
}
