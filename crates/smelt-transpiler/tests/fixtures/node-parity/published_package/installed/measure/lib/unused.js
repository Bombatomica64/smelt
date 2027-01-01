import { note } from "./log.js";
note("unused ran");
export function unused(value) {
  return with_no_such_name(value).atAll;
}
