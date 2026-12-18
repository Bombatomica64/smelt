export class Point { constructor(public x: number, public y: number) {} }
export namespace Point {
  export const origin = new Point(0, 0);
  export function add(a: Point, b: Point): Point { return new Point(a.x + b.x, a.y + b.y); }
}
export function area(w: number, h: number): number { return w * h * area.scale; }
export namespace area { export let scale = 2; }
export namespace Log {
  const lines: string[] = [];
  export function push(s: string): void { lines.push(s); }
  export function dump(): string { return lines.join("|"); }
  push("init");
}
