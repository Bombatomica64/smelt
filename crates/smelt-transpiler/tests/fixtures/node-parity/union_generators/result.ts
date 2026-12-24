import type { Later } from "./outcomes.ts";
export class Kept<T> { constructor(readonly value: T) {} *unwrap(): Generator<number, T, unknown> { yield 1; return this.value; } }
export class Lost<T> { constructor(readonly value: T) {} *unwrap(): Generator<number, T, unknown> { yield 2; return this.value; } }
export type Outcome<T> = Kept<T> | Lost<T>;
export type Wrapped<T> = Later<T>;
