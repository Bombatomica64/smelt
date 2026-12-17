import { measure } from "../ts/harness.mjs";
import * as app from "./stages/app.ts";
import * as esToolkit from "./stages/es-toolkit.ts";
import * as remeda from "./stages/remeda.ts";

const [name, show] = process.argv.slice(2);
const [half, stage] = name.split("/");
const { prepare, runStage, showStage } = { app, "es-toolkit": esToolkit, remeda }[half];
const input = prepare();
if (show) console.log(showStage(stage, input));
else console.log(JSON.stringify(measure(() => runStage(stage, input), () => 0)));
