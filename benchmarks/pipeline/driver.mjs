import { hashValue } from "../ts/cases.mjs";
import { measure, records } from "../ts/harness.mjs";
import { selectRows } from "./main.ts";

const rows = records(10_000, 8);
console.log(JSON.stringify(measure(() => selectRows(rows), out => hashValue(0, out))));
