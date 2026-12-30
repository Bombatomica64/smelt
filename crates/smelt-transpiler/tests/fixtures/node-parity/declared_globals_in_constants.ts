import { highest, most, result, twice } from "./values.ts";
function total(more: number): number { return most + twice.limit + more; }
console.log(result.join(), twice.text, twice.limit, most, highest, total(1));
(globalThis as any).limit = 9;
(globalThis as any).peak = 8;
(globalThis as any).isEmptyish = () => true;
console.log(result.join(), twice.text, twice.limit, most, highest, total(1));
export {};
