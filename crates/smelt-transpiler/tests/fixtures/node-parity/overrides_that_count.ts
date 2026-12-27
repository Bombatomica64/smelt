import { main as methods } from "./methods.ts";
import "./generic_methods.ts";
import { main as bases } from "./imported_bases.ts";
import { main as asynchronous } from "./imported_async.ts";
import "./caught.ts";
await methods();
await bases();
await asynchronous();
