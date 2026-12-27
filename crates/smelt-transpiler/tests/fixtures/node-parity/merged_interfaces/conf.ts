export interface Base { id: number }
export interface Named { label(): string }
export interface Conf<T> { a: T; pick(x: number): string }
export interface Conf<T> extends Base { b: T[]; pick(x: string): number }
export interface Conf<T> extends Named { c?: string }
export namespace Shop { export interface Order { n: number } export interface Order { ok: boolean } }
export class Shape { constructor(public ok: boolean) {} }
export namespace Shape {
  export interface Opts { w: number; ok: boolean }
  export const unit: Opts = { w: 1, ok: true };
}
export enum Mode { Fast, Slow }
export namespace Mode { export function other(m: Mode): Mode { return m === Mode.Fast ? Mode.Slow : Mode.Fast; } }
