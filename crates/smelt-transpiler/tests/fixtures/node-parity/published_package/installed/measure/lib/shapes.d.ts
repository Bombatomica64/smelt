export interface Shape {
  left: number;
  tags: string[];
}
export declare function shape(): Shape;
export declare class Gauge {
  #private;
  constructor(start: number);
  value: number;
  grow(by: number): this;
  get half(): number;
  toString(): string;
  static of(value: number): Gauge;
}
