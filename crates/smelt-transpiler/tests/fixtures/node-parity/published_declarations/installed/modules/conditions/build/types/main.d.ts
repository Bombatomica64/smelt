import type { Named } from "./names.js";
export { half } from "./parts/half.js";
export type { Named };
export interface Extra {
  tag: string;
}
export declare function label(item: Named): string;
