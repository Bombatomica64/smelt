import "./setup.ts";
export const called = scale(2);
export const text = `${size}${unit}`;
export const box = { width: scale(3), unit, nested: { size }, list: [size, scale(1)], label: `w${size}` };
export const lazy = { width: () => scale(3), get size() { return size; } };
export function sized(value = size, by = scale(value), label = `${by}${unit}`): string { return `${value} ${by} ${label}`; }
export const arrow = (value: number = scale(5)): number => value;
export class Panel {
  width = scale(1);
  unit = unit;
  text = `${this.width}${unit}`;
  static start = scale(10);
  static label = `s${size}`;
  constructor(readonly height = size) {}
  area(by = size): number { return this.width * by; }
}
export default scale(7);
export const chosen = size > 3 ? unit : "none";
