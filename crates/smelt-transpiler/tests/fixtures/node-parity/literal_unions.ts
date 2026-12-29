// Variables of a union of string literals, which are Rust enums where nothing but the
// texts of the union gets in.
import { run as absences } from "./absences.ts";
import { run as conversions } from "./conversions.ts";
import { run as texts } from "./texts.ts";
import { run as variables } from "./variables.ts";

variables();
conversions();
absences();
await texts();
