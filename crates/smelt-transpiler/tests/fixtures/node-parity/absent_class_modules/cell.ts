export class Cell<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  isNull(): boolean { return this.value === null; }
  isMissing(): boolean { return this.value === undefined; }
  or(d: T): T { return this.value ?? d; }
  set(value: T): this { this.value = value; return this; }
}
export function open(): Cell<number | null> { return new Cell<number | null>(null); }
export function same<T>(a: Cell<T>, b: Cell<T>): boolean { return a === b; }
export const shared: Cell<number | null>[] = [open(), new Cell<number | null>(4)];
export function plain(n: number): Cell<number> { return new Cell(n); }
