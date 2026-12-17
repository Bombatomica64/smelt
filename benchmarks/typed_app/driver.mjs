import { measure } from "../ts/harness.mjs";
import { prepare, runStage, showStage } from "./stages.ts";

const [stage, mode] = process.argv.slice(2);
const input = prepare();
if (mode === "show") process.stdout.write(showStage(stage, input) + "\n");
else console.log(JSON.stringify(measure(() => runStage(stage, input), value => value)));
