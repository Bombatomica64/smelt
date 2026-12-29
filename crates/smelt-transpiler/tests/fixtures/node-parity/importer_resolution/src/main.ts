import { createRequire } from "node:module";
import { doubled, left, leftVersion, shout } from "left";
import { right, rightVersion, describe } from "right";
import { answer, only } from "dual";
import { unit } from "@/unit";
import common from "./common.cts";

const require = createRequire(import.meta.url);

// One alias, three files: each importer's own project says which.
console.log(left.toUpperCase(), right.toFixed(2), unit.length);

// One package name, two packages: each importer finds its own.
const versions = [leftVersion.trim().length, rightVersion + 1];
console.log(versions.join());

// One package, two files: what asks for it says which.
const required = require("dual");
const text = answer.toUpperCase();
console.log(text, only, required.answer + 1);
console.log(common.required + 1, await common.imported());
const again = await import("dual");
console.log(again.answer.length, require("dual") === required);

console.log(shout("ab"), describe({ name: "circle" }), doubled({ name: "square", width: 3 }));
