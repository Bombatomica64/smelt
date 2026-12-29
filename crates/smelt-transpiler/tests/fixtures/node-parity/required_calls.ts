import "./reads.cts";
import "./values.cts";
import "./places.cts";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const m = require("./m.ts");
console.log("main", m.a + 1, m.count);
