// A record read at an arm it does not hold: each use that needs the narrow value
// throws inside the `try` around it, and the others answer as Node.
type Answer = Record<string, string> | Record<string, string[]>;
const make = (): Answer => {
  const out: Answer = {};
  (out as Record<string, string[]>)["k"] = ["v"];
  return out;
};
const wrong = make() as Record<string, string>;
const caught = (what: string, run: () => unknown): void => {
  try {
    console.log(what, run() !== undefined);
  } catch (error) {
    console.log(what, error instanceof TypeError);
  }
};
let steps = 0;
try {
  steps += 1;
  const one: string = wrong["k"];
  console.log(one.toUpperCase());
  steps += 1;
} catch (error) {
  console.log("read", error instanceof TypeError, steps);
}
try {
  for (const value of Object.values(wrong)) console.log(value.toUpperCase());
} catch (error) {
  console.log("values", error instanceof TypeError);
}
try {
  for (const [key, value] of Object.entries(wrong)) console.log(key, value.toUpperCase());
} catch (error) {
  console.log("entries", error instanceof TypeError);
}
try {
  const copy: Record<string, string> = { ...wrong, more: "m" };
  console.log(copy["k"].toUpperCase());
} catch (error) {
  console.log("spread", error instanceof TypeError);
}
try {
  if (wrong["k"].toUpperCase() === "V") console.log("no");
} catch (error) {
  console.log("branch", error instanceof TypeError);
}
caught("closure", () => wrong["k"]);
const key = Object.keys(wrong)[0] ?? "";
try {
  console.log(wrong[key].toUpperCase());
} catch (error) {
  console.log("computed", error instanceof TypeError);
} finally {
  console.log("finally", key in wrong, "z" in wrong);
}
console.log(wrong, JSON.stringify(wrong), Object.keys(wrong), wrong["z"]);
