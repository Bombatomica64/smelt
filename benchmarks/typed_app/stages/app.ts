import type { Month } from "../app/month.ts";
import { reportMonth } from "../app/report.ts";
import { sampleMonth } from "../data.ts";

export interface Inputs {
  month: Month;
}

export function prepare(): Inputs {
  return { month: sampleMonth() };
}

/** Run one stage. The number is a cheap read of the result, so no engine can skip the call. */
export function runStage(stage: string, input: Inputs): number {
  switch (stage) {
    case "total": return reportMonth(input.month).customers.dormant;
    default: throw new Error(`unknown stage ${stage}`);
  }
}

/** A stage's whole output, for the comparison between engines. */
export function showStage(stage: string, input: Inputs): string {
  switch (stage) {
    case "total": return JSON.stringify(reportMonth(input.month));
    default: throw new Error(`unknown stage ${stage}`);
  }
}
