// The last use of a value whose contents make the result, in each form main moved it.
interface Options { deep: boolean; label: string }
function pieces(text: string): string[] { return text.split(" "); }
function chosen(data: string): string { return pieces(/[a-z]/.test(data) ? data : data.toLowerCase()).join("-"); }
function joined(left: string[], right: string[]): string[] { return left.concat(right); }
function tail(items: string[]): string[] { return items.slice(1); }
function copied(items: string[]): string[] { return [...items]; }
function longer(text: string, more: string): string { return text + more; }
function members(found: Set<string>): string[] { return [...found.values()]; }
function held(found: Map<string, string[]>): string[][] { return [...found.values()]; }
function relabelled(options: Options): Options { return { ...options, label: "new" }; }

console.log(chosen("Has html"), chosen("ALL CAPS"));
console.log(joined(["a"], ["b", "c"]), tail(["a", "b", "c"]), copied(["x", "y"]));
console.log(longer("ab", "cd"), members(new Set(["s", "t", "s"])), held(new Map([["k", ["v"]], ["l", []]])));
console.log(relabelled({ deep: true, label: "old" }));

// The same values used once more afterwards: they keep what they had.
const list = ["a", "b"];
const text = "start";
const set = new Set(["one"]);
const map = new Map([["k", ["v"]]]);
const options: Options = { deep: false, label: "kept" };
const results = [joined(list, list), tail(list), copied(list), members(set)];
results[2]!.push("changed");
held(map)[0]!.push("seen");
console.log(results, longer(text, text), relabelled(options));
console.log(list, text, set, map, options);
