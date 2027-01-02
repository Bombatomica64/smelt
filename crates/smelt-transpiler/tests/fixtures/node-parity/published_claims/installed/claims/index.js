const state = { left: 1, right: "two", items: [1, "x", 3] };
export const limit = "ten";
export function count(text) {
  return text ? "3" : 3;
}
export function names(wrong) {
  return wrong ? "abc" : ["a", "b"];
}
export function maybe(empty) {
  return empty ? null : "here";
}
export function pair() {
  return state;
}
export function rows(box) {
  return box.rows;
}
export const wide = (box) => box.width;
export async function later(box) {
  return box.width;
}
export async function laterRows(box) {
  await null;
  return box.rows;
}
export class Box {
  constructor(from) {
    this.from = from;
  }
  get width() {
    return this.from.width;
  }
  text() {
    return String(this.from.width);
  }
  static made(from) {
    return from.made;
  }
}
