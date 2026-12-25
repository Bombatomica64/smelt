import { report, count } from "./reports.ts";

for (let i = 0; i < 150; i++) {
  report("round", i);
  console.log("TypeScript", i);
}
count(200);
console.log("between");
count(200);
