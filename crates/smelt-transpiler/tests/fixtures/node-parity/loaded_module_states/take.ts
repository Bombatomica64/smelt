export const take = (m: typeof import("./self-seen.ts")): string => m.hoisted() + m.fixed;
