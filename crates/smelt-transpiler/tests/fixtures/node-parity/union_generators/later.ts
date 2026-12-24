import type { Outcome } from "./outcomes.ts";
export class Later<T> { constructor(readonly promise: Promise<Outcome<T>>) {}
  async *unwrap(): AsyncGenerator<number, T, unknown> { return yield* await this.promise.then((outcome) => outcome.unwrap()); } }
