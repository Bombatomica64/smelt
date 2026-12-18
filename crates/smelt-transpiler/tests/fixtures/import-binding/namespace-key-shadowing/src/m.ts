export let shown = 3;
export namespace Ns { export let shown = 3; }
export function reduce(xs: number[]): number { return xs.length; }
export function map(xs: number[], f: (x: number) => number): number[] { return xs.map(f); }
export class Box { v = 1; }
