import type { Left } from "./main.ts";
export interface Right<U> { label: U; left?: Left<U[]> }
export class Tree<T> { constructor(public value: T, public under: Tree<[T, T]> | null = null) {} }
