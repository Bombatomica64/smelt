export interface Pair {
  left: number;
  right: number;
  items: number[];
}
export declare const limit: number;
export declare function count(text: boolean): number;
export declare function names(wrong: boolean): string[];
export declare function maybe(empty: boolean): string;
export declare function pair(): Pair;
export declare function rows(box: any): number[];
export declare const wide: (box: any) => number;
export declare function later(box: any): Promise<number>;
export declare function laterRows(box: any): Promise<number[]>;
export declare class Box {
  constructor(from: any);
  from: any;
  get width(): number;
  text(): number;
  static made(from: any): string;
}
