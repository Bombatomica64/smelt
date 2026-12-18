import { n } from "./effects.ts";
let count = 0;
function make(): { items: number[] } {
  count++;
  console.log("made", count, n);
  return { items: [] };
}
export default make();
export const box = make();
import self from "./boxes.ts";
export function more(): void {
  self.items.push(count);
}
