import { box } from "./boxes.ts";
let made = 0;
function init(): number[] {
  made++;
  console.log("init", made);
  return [];
}
export namespace N {
  export const a = init();
  export function size(): number {
    return a.length;
  }
}
console.log("space size", N.size(), box.items.length);
