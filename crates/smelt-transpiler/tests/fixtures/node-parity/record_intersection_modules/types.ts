import type { More } from "./more.ts";
export interface Base { base: string }
export type Both = Base & More;
