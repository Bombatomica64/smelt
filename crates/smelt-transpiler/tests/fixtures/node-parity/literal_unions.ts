// Unions of string literals, which are Rust enums where nothing but the texts of the union gets in.
import { run as absences } from "./absences.ts";
import { run as conversions } from "./conversions.ts";
import { run as texts } from "./texts.ts";
import "./arms.ts";
import "./classes.ts";
import { run as inside } from "./inside.ts";
import "./operations.ts";
import { run as promises } from "./promises.ts";
import "./records.ts";
import "./shapes.ts";
import "./wrong_text.ts";
import { run as variables } from "./variables.ts";

variables();
conversions();
absences();
await texts();
await inside();
await promises();
