/** Repeatable numbers, so that every engine sees the same trading days. */
export class Random {
  private state: number;
  constructor(seed: number) { this.state = seed; }
  next(limit: number): number {
    this.state = (this.state * 48271) % 2147483647;
    return this.state % limit;
  }
}
