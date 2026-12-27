export interface Order { id: number; ok: boolean }
export type Line = { sku: string; ok: boolean };
export class Box {
  constructor(public n: number, public ok: boolean) {}
  twice(): number { return this.n * 2; }
}
export default interface Parcel { weight: number; ok: boolean }
export namespace Shop {
  export interface Order { sku: string; ok: boolean }
  export namespace Deep { export interface Order { n: number; ok: boolean } }
}
export type Pair<A, B> = { first: A; second: B; ok: boolean };
export type Named = Pair<string, number>;
export type Status = "on" | "off";
export enum Mode { Day = "day", Night = "night" }
export type Entry = { status: Status; pair: Named; when: Mode };
export type Circle = { kind: "circle"; r: number };
export type Square = { kind: "square"; s: number };
export type Shape = Circle | Square;

export const orders = (): Order[] => [{ id: 1, ok: true }, { id: 2, ok: false }];
export const lines = (): Line[] => [{ sku: "a", ok: true }, { sku: "b", ok: false }];
export const boxes = (): Box[] => [new Box(4, true), new Box(5, false)];
export const parcels = (): Parcel[] => [{ weight: 3, ok: true }];
export const shop = (): Shop.Order[] => [{ sku: "s", ok: true }];
export const deep = (): Shop.Deep.Order[] => [{ n: 8, ok: true }];
export const entries = (): Entry[] => [
  { status: "on", pair: { first: "p", second: 1, ok: true }, when: Mode.Day },
  { status: "off", pair: { first: "q", second: 2, ok: false }, when: Mode.Night },
];
export const pairs = (): Pair<number, Named>[] => [
  { first: 1, second: { first: "i", second: 5, ok: false }, ok: true },
];
export const shapes = (): Shape[] => [{ kind: "circle", r: 1 }, { kind: "square", s: 2 }];
export const isCircle = (shape: Shape): shape is Circle => shape.kind === "circle";
export const isLight = (parcel: Parcel, index: number): boolean => parcel.weight + index < 5;
