export {};
class HTTPException extends Error { readonly status: number; constructor(status: number, o?: { message?: string }) { super(o?.message); this.status = status; } getResponse(): string { return `R${this.status}:${this.message}`; } }
interface HTTPResponseError extends Error { getResponse: () => string }
const given = Object.assign(new Error("given"), { getResponse: () => "G" });
const errors: Error[] = [new HTTPException(504, { message: "late" }), given, new TypeError("plain")];
const inside = (err: Error | HTTPResponseError): string => {
  if ("getResponse" in err) { return err.getResponse(); }
  else { return "none " + err.name + " " + err.message; }
};
const called = (err: Error | HTTPResponseError): string => {
  const own = err as Partial<HTTPResponseError>;
  return typeof own.getResponse === "function" ? own.getResponse() : "no " + typeof own.getResponse;
};
const optional = (err: Error | HTTPResponseError): string => (err as Partial<HTTPResponseError>).getResponse?.() ?? "absent";
for (const err of errors) {
  console.log(inside(err), "|", called(err), "|", optional(err));
  const either: Error | HTTPResponseError = err;
  console.log("getResponse" in either, "message" in either, "cause" in either, "getResponse" in err, "message" in err, "toString" in err, "status" in err);
}
console.log(inside(new HTTPException(408, { message: "direct" })), inside({ name: "N", message: "record", getResponse: () => "rec" }));
type Other = { text: string };
const wide = (v: Error | Other): string => ("status" in v ? "status " + String(v.status) : "text" in v ? v.text : v.message);
console.log(wide(errors[0]!), wide(errors[2]!), wide({ text: "t" }));
const signal: AbortSignal | Other = AbortSignal.abort() as AbortSignal | Other;
console.log("aborted" in signal, "text" in signal, "aborted" in AbortSignal.abort(), "nothing" in signal);
const key: string = ["getResponse", "nope"][0]!;
console.log(errors.map((err) => key in err), errors.map((err) => Object.hasOwn(err, "getResponse")), errors.map((err) => Object.hasOwn(err, "status")));
