// A pattern built at run time throws where it is constructed.
function build(pattern: string, flags: string): string {
  try {
    const made = new RegExp(pattern, flags);
    return `made /${made.source}/${made.flags}`;
  } catch (error) {
    return error instanceof SyntaxError ? "SyntaxError" : `other ${String(error)}`;
  }
}
const patterns = ["[", "(", ")", "a**", "*", "\\", "(?<n>a)(?<n>b)", "[b-a]", "a{2,1}", "(?<=a)b", "(?i:a)b", "a{", "]", "}", "(?<1a>x)", "", "a/b"];
for (const p of patterns) console.log(JSON.stringify(p), build(p, ""), "|", build(p, "u"));
for (const f of ["gg", "x", "uv", "gimsuyd", "yg", "v", "G", ""]) console.log("flags", JSON.stringify(f), build("a", f));
console.log("class", build("[a&&b]", "v"), build("[(]", "v"), build("\\p{L}", "u"), build("\\p{Nope}", "u"), build("\\-", "u"));

// So does one written out that the language refuses, whether it is used or not.
function attempt(what: string, make: () => RegExp): void {
  try {
    console.log(what, "made", make().source);
  } catch (error) {
    console.log(what, error instanceof SyntaxError);
  }
}
attempt("open class", () => new RegExp("["));
attempt("called", () => RegExp("("));
attempt("twice the flag", () => new RegExp("a", "gg"));
attempt("unknown flag", () => new RegExp("a", "k"));
attempt("lone brace", () => new RegExp("}", "u"));
attempt("valid", () => new RegExp("}"));
let after = "not reached";
try {
  new RegExp("[");
  after = "reached";
} catch {
  after = "caught";
}
console.log(after);
