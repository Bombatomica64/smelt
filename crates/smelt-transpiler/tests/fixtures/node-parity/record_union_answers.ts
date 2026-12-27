// The answer of Hono's getQueryParams: one record among other arms, entries of two kinds.
type Answer = string | undefined | Record<string, string> | string[] | Record<string, string[]>;
const parse = (query: string, key?: string, multiple?: boolean): Answer => {
  const results: Record<string, string> | Record<string, string[]> = {};
  for (const part of query.split("&")) {
    const [name = "", value = ""] = part.split("=");
    if (multiple) {
      if (!(results[name] && Array.isArray(results[name]))) {
        results[name] = [];
      }
      (results[name] as string[]).push(value);
    } else {
      results[name] ??= value;
    }
  }
  return key ? results[key] : results;
};
const one = parse as (query: string, key?: string) => string | undefined | Record<string, string>;
const all = (query: string, key?: string): string[] | undefined | Record<string, string[]> =>
  parse(query, key, true) as string[] | undefined | Record<string, string[]>;
const first = one("a=1&b=2&a=3") as Record<string, string>;
first["c"] = "4";
console.log(JSON.stringify(first), one("a=1", "a"), one("a=1", "z"));
const many = all("a=1&b=2&a=3") as Record<string, string[]>;
many["a"]!.push("5");
many["c"] = ["6"];
console.log(JSON.stringify(many), JSON.stringify(all("a=1&a=2", "a")), all("a=1", "z"));
const shown = (answer: Answer): string =>
  typeof answer === "string" ? `text ${answer}` : Array.isArray(answer) ? `list ${answer.length}` : answer === undefined ? "none" : `record ${Object.keys(answer).length}`;
console.log(shown(first), shown(many), shown("x"), shown(["y"]), shown(undefined), shown(parse("q=1", "q", true)));

const size = (answer: string | undefined | Record<string, string>): number =>
  typeof answer === "string" ? -1 : answer === undefined ? 0 : Object.keys(answer).length;
const last = (answer: string[] | undefined | Record<string, string>): string => {
  if (Array.isArray(answer)) return answer.join();
  if (answer === undefined) return "none";
  answer["seen"] = "yes";
  return JSON.stringify({ ...answer }) + ("a" in answer);
};
const given = { a: "1" };
console.log(size(given), size("x"), size(undefined), last(given), last(["p", "q"]), last(undefined), JSON.stringify(given));
