export { log } from "./lib/log.js";
export * from "./lib/unused.js";
export * from "./lib/shapes.js";
import "./lib/last.js";
export function total(list) {
  return list.reduce((sum, item) => sum + item, 0);
}
export function area({ width, height = 2 }) {
  return width * height;
}
export function keep(value) {
  return value;
}
export function sumAll() {
  let sum = 0;
  for (const item of arguments) sum += item;
  return sum;
}
export const pick = (...given) => given[0];
export function spare(left, right, seen) {
  return seen ? -1 : left + right;
}
export const joined = (first, second, ...rest) => {
  if (rest.length) second = joined(second, ...rest);
  return second === undefined ? first : `${first}/${second}`;
};
export function widest(drawn, options) {
  const most = drawn.reduce((most, one) => Math.max(most, one.left), 0);
  return options?.round ? options.round(most) : most;
}
var standard = { inch: 2.54 };
export { standard as default };
