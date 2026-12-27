import type { Report } from "./report.ts";
console.log("model runs");
export interface Order { id: number; ok: boolean; report?: Report }
export function load(): Order[] { return [{ id: 1, ok: true }, { id: 2, ok: false }]; }
