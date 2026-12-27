// Each type names one declared further down.
interface Match {
  ordinal: MatchFn<number, { unit: Unit }>;
}
type MatchFn<Result, Extra> = (text: string, extra?: Extra) => { value: Result; rest: string } | null;
type Unit = "second" | "minute";

const match: Match = {
  ordinal: (text, extra) => ({ value: text.length, rest: extra?.unit ?? "none" }),
};
console.log(match.ordinal("abc", { unit: "minute" })?.rest, match.ordinal("abc")?.value);
