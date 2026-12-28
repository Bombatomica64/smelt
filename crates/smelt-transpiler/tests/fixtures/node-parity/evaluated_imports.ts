import type { Never } from "./never.ts"; import { report } from "./report.ts"; import "./effect.ts"
import{load}from"./model.ts"; /* one line, several imports */ import { type Late, log } from "./log.ts";
import { type OnlyType } from "./braces.ts";
export type { Again } from "./again.ts";

const text = `
import { nothing } from "./nothing.ts";
`;
const n: Never = { n: 1 };
const l: Late = { l: 2 };
const o: OnlyType = { o: 3 };
log(`main ${n.n + l.l + o.o} ${text.trim().length}`);
const orders = load();
const r = report(orders);
orders[0].report = r;
r.good[0].id = 77;
console.log(orders[0].id, r.good[0] === orders[0], r.good[0].report === r, r.bad.length);
