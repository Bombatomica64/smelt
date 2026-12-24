// `instanceof` for every host class with a typed form. Each class is held alone (`c`), beside
// `null` (`n`), beside `null` and `undefined` (`nu`) and beside a `string` (`s`), and asked for
// itself (`own`), for a class it is not (`other`) and for a class above or below it (`base`).
// The rows named after two classes hold an instance of the second in a slot typed as the first.
interface Key { k: number }
class Shape { side = 1; }
class Square extends Shape { edge = 2; }
class Failure extends Error {}
class Registry extends Map<string, number> { tag = 1; }
function Promise_c_own(v: Promise<number>): boolean { return v instanceof Promise; }
function Promise_c_other(v: Promise<number>): boolean { return v instanceof Map; }
console.log("Promise c", Promise_c_own(Promise.resolve(1)), Promise_c_other(Promise.resolve(1)));
function Promise_n_own(v: (Promise<number>) | null): boolean { return v instanceof Promise; }
function Promise_n_other(v: (Promise<number>) | null): boolean { return v instanceof Map; }
console.log("Promise n", Promise_n_own(Promise.resolve(1)), Promise_n_own(null), Promise_n_other(Promise.resolve(1)), Promise_n_other(null));
function Promise_nu_own(v: (Promise<number>) | null | undefined): boolean { return v instanceof Promise; }
function Promise_nu_other(v: (Promise<number>) | null | undefined): boolean { return v instanceof Map; }
console.log("Promise nu", Promise_nu_own(Promise.resolve(1)), Promise_nu_own(null), Promise_nu_own(undefined), Promise_nu_other(Promise.resolve(1)), Promise_nu_other(null), Promise_nu_other(undefined));
function Promise_s_own(v: (Promise<number>) | string): boolean { return v instanceof Promise; }
function Promise_s_other(v: (Promise<number>) | string): boolean { return v instanceof Map; }
console.log("Promise s", Promise_s_own(Promise.resolve(1)), Promise_s_own("s"), Promise_s_other(Promise.resolve(1)), Promise_s_other("s"));
function RegExp_c_own(v: RegExp): boolean { return v instanceof RegExp; }
function RegExp_c_other(v: RegExp): boolean { return v instanceof Map; }
console.log("RegExp c", RegExp_c_own(/a/), RegExp_c_other(/a/));
function RegExp_n_own(v: (RegExp) | null): boolean { return v instanceof RegExp; }
function RegExp_n_other(v: (RegExp) | null): boolean { return v instanceof Map; }
console.log("RegExp n", RegExp_n_own(/a/), RegExp_n_own(null), RegExp_n_other(/a/), RegExp_n_other(null));
function RegExp_nu_own(v: (RegExp) | null | undefined): boolean { return v instanceof RegExp; }
function RegExp_nu_other(v: (RegExp) | null | undefined): boolean { return v instanceof Map; }
console.log("RegExp nu", RegExp_nu_own(/a/), RegExp_nu_own(null), RegExp_nu_own(undefined), RegExp_nu_other(/a/), RegExp_nu_other(null), RegExp_nu_other(undefined));
function RegExp_s_own(v: (RegExp) | string): boolean { return v instanceof RegExp; }
function RegExp_s_other(v: (RegExp) | string): boolean { return v instanceof Map; }
console.log("RegExp s", RegExp_s_own(/a/), RegExp_s_own("s"), RegExp_s_other(/a/), RegExp_s_other("s"));
function Date_c_own(v: Date): boolean { return v instanceof Date; }
function Date_c_other(v: Date): boolean { return v instanceof Map; }
console.log("Date c", Date_c_own(new Date(0)), Date_c_other(new Date(0)));
function Date_n_own(v: (Date) | null): boolean { return v instanceof Date; }
function Date_n_other(v: (Date) | null): boolean { return v instanceof Map; }
console.log("Date n", Date_n_own(new Date(0)), Date_n_own(null), Date_n_other(new Date(0)), Date_n_other(null));
function Date_nu_own(v: (Date) | null | undefined): boolean { return v instanceof Date; }
function Date_nu_other(v: (Date) | null | undefined): boolean { return v instanceof Map; }
console.log("Date nu", Date_nu_own(new Date(0)), Date_nu_own(null), Date_nu_own(undefined), Date_nu_other(new Date(0)), Date_nu_other(null), Date_nu_other(undefined));
function Date_s_own(v: (Date) | string): boolean { return v instanceof Date; }
function Date_s_other(v: (Date) | string): boolean { return v instanceof Map; }
console.log("Date s", Date_s_own(new Date(0)), Date_s_own("s"), Date_s_other(new Date(0)), Date_s_other("s"));
function Map_c_own(v: Map<string, number>): boolean { return v instanceof Map; }
function Map_c_other(v: Map<string, number>): boolean { return v instanceof Set; }
console.log("Map c", Map_c_own(new Map([["a", 1]])), Map_c_other(new Map([["a", 1]])));
function Map_n_own(v: (Map<string, number>) | null): boolean { return v instanceof Map; }
function Map_n_other(v: (Map<string, number>) | null): boolean { return v instanceof Set; }
console.log("Map n", Map_n_own(new Map([["a", 1]])), Map_n_own(null), Map_n_other(new Map([["a", 1]])), Map_n_other(null));
function Map_nu_own(v: (Map<string, number>) | null | undefined): boolean { return v instanceof Map; }
function Map_nu_other(v: (Map<string, number>) | null | undefined): boolean { return v instanceof Set; }
console.log("Map nu", Map_nu_own(new Map([["a", 1]])), Map_nu_own(null), Map_nu_own(undefined), Map_nu_other(new Map([["a", 1]])), Map_nu_other(null), Map_nu_other(undefined));
function Map_s_own(v: (Map<string, number>) | string): boolean { return v instanceof Map; }
function Map_s_other(v: (Map<string, number>) | string): boolean { return v instanceof Set; }
console.log("Map s", Map_s_own(new Map([["a", 1]])), Map_s_own("s"), Map_s_other(new Map([["a", 1]])), Map_s_other("s"));
function Set_c_own(v: Set<number>): boolean { return v instanceof Set; }
function Set_c_other(v: Set<number>): boolean { return v instanceof Map; }
console.log("Set c", Set_c_own(new Set([1])), Set_c_other(new Set([1])));
function Set_n_own(v: (Set<number>) | null): boolean { return v instanceof Set; }
function Set_n_other(v: (Set<number>) | null): boolean { return v instanceof Map; }
console.log("Set n", Set_n_own(new Set([1])), Set_n_own(null), Set_n_other(new Set([1])), Set_n_other(null));
function Set_nu_own(v: (Set<number>) | null | undefined): boolean { return v instanceof Set; }
function Set_nu_other(v: (Set<number>) | null | undefined): boolean { return v instanceof Map; }
console.log("Set nu", Set_nu_own(new Set([1])), Set_nu_own(null), Set_nu_own(undefined), Set_nu_other(new Set([1])), Set_nu_other(null), Set_nu_other(undefined));
function Set_s_own(v: (Set<number>) | string): boolean { return v instanceof Set; }
function Set_s_other(v: (Set<number>) | string): boolean { return v instanceof Map; }
console.log("Set s", Set_s_own(new Set([1])), Set_s_own("s"), Set_s_other(new Set([1])), Set_s_other("s"));
function WeakMap_c_own(v: WeakMap<Key, number>): boolean { return v instanceof WeakMap; }
function WeakMap_c_other(v: WeakMap<Key, number>): boolean { return v instanceof Map; }
function WeakMap_c_base(v: WeakMap<Key, number>): boolean { return v instanceof WeakSet; }
console.log("WeakMap c", WeakMap_c_own(new WeakMap<Key, number>()), WeakMap_c_other(new WeakMap<Key, number>()), WeakMap_c_base(new WeakMap<Key, number>()));
function WeakMap_n_own(v: (WeakMap<Key, number>) | null): boolean { return v instanceof WeakMap; }
function WeakMap_n_other(v: (WeakMap<Key, number>) | null): boolean { return v instanceof Map; }
function WeakMap_n_base(v: (WeakMap<Key, number>) | null): boolean { return v instanceof WeakSet; }
console.log("WeakMap n", WeakMap_n_own(new WeakMap<Key, number>()), WeakMap_n_own(null), WeakMap_n_other(new WeakMap<Key, number>()), WeakMap_n_other(null), WeakMap_n_base(new WeakMap<Key, number>()), WeakMap_n_base(null));
function WeakMap_nu_own(v: (WeakMap<Key, number>) | null | undefined): boolean { return v instanceof WeakMap; }
function WeakMap_nu_other(v: (WeakMap<Key, number>) | null | undefined): boolean { return v instanceof Map; }
function WeakMap_nu_base(v: (WeakMap<Key, number>) | null | undefined): boolean { return v instanceof WeakSet; }
console.log("WeakMap nu", WeakMap_nu_own(new WeakMap<Key, number>()), WeakMap_nu_own(null), WeakMap_nu_own(undefined), WeakMap_nu_other(new WeakMap<Key, number>()), WeakMap_nu_other(null), WeakMap_nu_other(undefined), WeakMap_nu_base(new WeakMap<Key, number>()), WeakMap_nu_base(null), WeakMap_nu_base(undefined));
function WeakMap_s_own(v: (WeakMap<Key, number>) | string): boolean { return v instanceof WeakMap; }
function WeakMap_s_other(v: (WeakMap<Key, number>) | string): boolean { return v instanceof Map; }
function WeakMap_s_base(v: (WeakMap<Key, number>) | string): boolean { return v instanceof WeakSet; }
console.log("WeakMap s", WeakMap_s_own(new WeakMap<Key, number>()), WeakMap_s_own("s"), WeakMap_s_other(new WeakMap<Key, number>()), WeakMap_s_other("s"), WeakMap_s_base(new WeakMap<Key, number>()), WeakMap_s_base("s"));
function WeakSet_c_own(v: WeakSet<Key>): boolean { return v instanceof WeakSet; }
function WeakSet_c_other(v: WeakSet<Key>): boolean { return v instanceof Map; }
console.log("WeakSet c", WeakSet_c_own(new WeakSet<Key>()), WeakSet_c_other(new WeakSet<Key>()));
function WeakSet_n_own(v: (WeakSet<Key>) | null): boolean { return v instanceof WeakSet; }
function WeakSet_n_other(v: (WeakSet<Key>) | null): boolean { return v instanceof Map; }
console.log("WeakSet n", WeakSet_n_own(new WeakSet<Key>()), WeakSet_n_own(null), WeakSet_n_other(new WeakSet<Key>()), WeakSet_n_other(null));
function WeakSet_nu_own(v: (WeakSet<Key>) | null | undefined): boolean { return v instanceof WeakSet; }
function WeakSet_nu_other(v: (WeakSet<Key>) | null | undefined): boolean { return v instanceof Map; }
console.log("WeakSet nu", WeakSet_nu_own(new WeakSet<Key>()), WeakSet_nu_own(null), WeakSet_nu_own(undefined), WeakSet_nu_other(new WeakSet<Key>()), WeakSet_nu_other(null), WeakSet_nu_other(undefined));
function WeakSet_s_own(v: (WeakSet<Key>) | string): boolean { return v instanceof WeakSet; }
function WeakSet_s_other(v: (WeakSet<Key>) | string): boolean { return v instanceof Map; }
console.log("WeakSet s", WeakSet_s_own(new WeakSet<Key>()), WeakSet_s_own("s"), WeakSet_s_other(new WeakSet<Key>()), WeakSet_s_other("s"));
function Error_c_own(v: Error): boolean { return v instanceof Error; }
function Error_c_other(v: Error): boolean { return v instanceof Map; }
function Error_c_base(v: Error): boolean { return v instanceof TypeError; }
console.log("Error c", Error_c_own(new Error("x")), Error_c_other(new Error("x")), Error_c_base(new Error("x")));
function Error_n_own(v: (Error) | null): boolean { return v instanceof Error; }
function Error_n_other(v: (Error) | null): boolean { return v instanceof Map; }
function Error_n_base(v: (Error) | null): boolean { return v instanceof TypeError; }
console.log("Error n", Error_n_own(new Error("x")), Error_n_own(null), Error_n_other(new Error("x")), Error_n_other(null), Error_n_base(new Error("x")), Error_n_base(null));
function Error_nu_own(v: (Error) | null | undefined): boolean { return v instanceof Error; }
function Error_nu_other(v: (Error) | null | undefined): boolean { return v instanceof Map; }
function Error_nu_base(v: (Error) | null | undefined): boolean { return v instanceof TypeError; }
console.log("Error nu", Error_nu_own(new Error("x")), Error_nu_own(null), Error_nu_own(undefined), Error_nu_other(new Error("x")), Error_nu_other(null), Error_nu_other(undefined), Error_nu_base(new Error("x")), Error_nu_base(null), Error_nu_base(undefined));
function Error_s_own(v: (Error) | string): boolean { return v instanceof Error; }
function Error_s_other(v: (Error) | string): boolean { return v instanceof Map; }
function Error_s_base(v: (Error) | string): boolean { return v instanceof TypeError; }
console.log("Error s", Error_s_own(new Error("x")), Error_s_own("s"), Error_s_other(new Error("x")), Error_s_other("s"), Error_s_base(new Error("x")), Error_s_base("s"));
function TypeError_c_own(v: TypeError): boolean { return v instanceof TypeError; }
function TypeError_c_other(v: TypeError): boolean { return v instanceof Map; }
function TypeError_c_base(v: TypeError): boolean { return v instanceof Error; }
console.log("TypeError c", TypeError_c_own(new TypeError("x")), TypeError_c_other(new TypeError("x")), TypeError_c_base(new TypeError("x")));
function TypeError_n_own(v: (TypeError) | null): boolean { return v instanceof TypeError; }
function TypeError_n_other(v: (TypeError) | null): boolean { return v instanceof Map; }
function TypeError_n_base(v: (TypeError) | null): boolean { return v instanceof Error; }
console.log("TypeError n", TypeError_n_own(new TypeError("x")), TypeError_n_own(null), TypeError_n_other(new TypeError("x")), TypeError_n_other(null), TypeError_n_base(new TypeError("x")), TypeError_n_base(null));
function TypeError_nu_own(v: (TypeError) | null | undefined): boolean { return v instanceof TypeError; }
function TypeError_nu_other(v: (TypeError) | null | undefined): boolean { return v instanceof Map; }
function TypeError_nu_base(v: (TypeError) | null | undefined): boolean { return v instanceof Error; }
console.log("TypeError nu", TypeError_nu_own(new TypeError("x")), TypeError_nu_own(null), TypeError_nu_own(undefined), TypeError_nu_other(new TypeError("x")), TypeError_nu_other(null), TypeError_nu_other(undefined), TypeError_nu_base(new TypeError("x")), TypeError_nu_base(null), TypeError_nu_base(undefined));
function TypeError_s_own(v: (TypeError) | string): boolean { return v instanceof TypeError; }
function TypeError_s_other(v: (TypeError) | string): boolean { return v instanceof Map; }
function TypeError_s_base(v: (TypeError) | string): boolean { return v instanceof Error; }
console.log("TypeError s", TypeError_s_own(new TypeError("x")), TypeError_s_own("s"), TypeError_s_other(new TypeError("x")), TypeError_s_other("s"), TypeError_s_base(new TypeError("x")), TypeError_s_base("s"));
function RangeError_c_own(v: RangeError): boolean { return v instanceof RangeError; }
function RangeError_c_other(v: RangeError): boolean { return v instanceof Map; }
function RangeError_c_base(v: RangeError): boolean { return v instanceof Error; }
console.log("RangeError c", RangeError_c_own(new RangeError("x")), RangeError_c_other(new RangeError("x")), RangeError_c_base(new RangeError("x")));
function RangeError_n_own(v: (RangeError) | null): boolean { return v instanceof RangeError; }
function RangeError_n_other(v: (RangeError) | null): boolean { return v instanceof Map; }
function RangeError_n_base(v: (RangeError) | null): boolean { return v instanceof Error; }
console.log("RangeError n", RangeError_n_own(new RangeError("x")), RangeError_n_own(null), RangeError_n_other(new RangeError("x")), RangeError_n_other(null), RangeError_n_base(new RangeError("x")), RangeError_n_base(null));
function RangeError_nu_own(v: (RangeError) | null | undefined): boolean { return v instanceof RangeError; }
function RangeError_nu_other(v: (RangeError) | null | undefined): boolean { return v instanceof Map; }
function RangeError_nu_base(v: (RangeError) | null | undefined): boolean { return v instanceof Error; }
console.log("RangeError nu", RangeError_nu_own(new RangeError("x")), RangeError_nu_own(null), RangeError_nu_own(undefined), RangeError_nu_other(new RangeError("x")), RangeError_nu_other(null), RangeError_nu_other(undefined), RangeError_nu_base(new RangeError("x")), RangeError_nu_base(null), RangeError_nu_base(undefined));
function RangeError_s_own(v: (RangeError) | string): boolean { return v instanceof RangeError; }
function RangeError_s_other(v: (RangeError) | string): boolean { return v instanceof Map; }
function RangeError_s_base(v: (RangeError) | string): boolean { return v instanceof Error; }
console.log("RangeError s", RangeError_s_own(new RangeError("x")), RangeError_s_own("s"), RangeError_s_other(new RangeError("x")), RangeError_s_other("s"), RangeError_s_base(new RangeError("x")), RangeError_s_base("s"));
function DOMException_c_own(v: DOMException): boolean { return v instanceof DOMException; }
function DOMException_c_other(v: DOMException): boolean { return v instanceof Map; }
function DOMException_c_base(v: DOMException): boolean { return v instanceof Error; }
console.log("DOMException c", DOMException_c_own(new DOMException("x")), DOMException_c_other(new DOMException("x")), DOMException_c_base(new DOMException("x")));
function DOMException_n_own(v: (DOMException) | null): boolean { return v instanceof DOMException; }
function DOMException_n_other(v: (DOMException) | null): boolean { return v instanceof Map; }
function DOMException_n_base(v: (DOMException) | null): boolean { return v instanceof Error; }
console.log("DOMException n", DOMException_n_own(new DOMException("x")), DOMException_n_own(null), DOMException_n_other(new DOMException("x")), DOMException_n_other(null), DOMException_n_base(new DOMException("x")), DOMException_n_base(null));
function DOMException_nu_own(v: (DOMException) | null | undefined): boolean { return v instanceof DOMException; }
function DOMException_nu_other(v: (DOMException) | null | undefined): boolean { return v instanceof Map; }
function DOMException_nu_base(v: (DOMException) | null | undefined): boolean { return v instanceof Error; }
console.log("DOMException nu", DOMException_nu_own(new DOMException("x")), DOMException_nu_own(null), DOMException_nu_own(undefined), DOMException_nu_other(new DOMException("x")), DOMException_nu_other(null), DOMException_nu_other(undefined), DOMException_nu_base(new DOMException("x")), DOMException_nu_base(null), DOMException_nu_base(undefined));
function DOMException_s_own(v: (DOMException) | string): boolean { return v instanceof DOMException; }
function DOMException_s_other(v: (DOMException) | string): boolean { return v instanceof Map; }
function DOMException_s_base(v: (DOMException) | string): boolean { return v instanceof Error; }
console.log("DOMException s", DOMException_s_own(new DOMException("x")), DOMException_s_own("s"), DOMException_s_other(new DOMException("x")), DOMException_s_other("s"), DOMException_s_base(new DOMException("x")), DOMException_s_base("s"));
function URL_c_own(v: URL): boolean { return v instanceof URL; }
function URL_c_other(v: URL): boolean { return v instanceof Map; }
console.log("URL c", URL_c_own(new URL("http://a.b/")), URL_c_other(new URL("http://a.b/")));
function URL_n_own(v: (URL) | null): boolean { return v instanceof URL; }
function URL_n_other(v: (URL) | null): boolean { return v instanceof Map; }
console.log("URL n", URL_n_own(new URL("http://a.b/")), URL_n_own(null), URL_n_other(new URL("http://a.b/")), URL_n_other(null));
function URL_nu_own(v: (URL) | null | undefined): boolean { return v instanceof URL; }
function URL_nu_other(v: (URL) | null | undefined): boolean { return v instanceof Map; }
console.log("URL nu", URL_nu_own(new URL("http://a.b/")), URL_nu_own(null), URL_nu_own(undefined), URL_nu_other(new URL("http://a.b/")), URL_nu_other(null), URL_nu_other(undefined));
function URL_s_own(v: (URL) | string): boolean { return v instanceof URL; }
function URL_s_other(v: (URL) | string): boolean { return v instanceof Map; }
console.log("URL s", URL_s_own(new URL("http://a.b/")), URL_s_own("s"), URL_s_other(new URL("http://a.b/")), URL_s_other("s"));
function URLSearchParams_c_own(v: URLSearchParams): boolean { return v instanceof URLSearchParams; }
function URLSearchParams_c_other(v: URLSearchParams): boolean { return v instanceof Map; }
console.log("URLSearchParams c", URLSearchParams_c_own(new URLSearchParams("a=1")), URLSearchParams_c_other(new URLSearchParams("a=1")));
function URLSearchParams_n_own(v: (URLSearchParams) | null): boolean { return v instanceof URLSearchParams; }
function URLSearchParams_n_other(v: (URLSearchParams) | null): boolean { return v instanceof Map; }
console.log("URLSearchParams n", URLSearchParams_n_own(new URLSearchParams("a=1")), URLSearchParams_n_own(null), URLSearchParams_n_other(new URLSearchParams("a=1")), URLSearchParams_n_other(null));
function URLSearchParams_nu_own(v: (URLSearchParams) | null | undefined): boolean { return v instanceof URLSearchParams; }
function URLSearchParams_nu_other(v: (URLSearchParams) | null | undefined): boolean { return v instanceof Map; }
console.log("URLSearchParams nu", URLSearchParams_nu_own(new URLSearchParams("a=1")), URLSearchParams_nu_own(null), URLSearchParams_nu_own(undefined), URLSearchParams_nu_other(new URLSearchParams("a=1")), URLSearchParams_nu_other(null), URLSearchParams_nu_other(undefined));
function URLSearchParams_s_own(v: (URLSearchParams) | string): boolean { return v instanceof URLSearchParams; }
function URLSearchParams_s_other(v: (URLSearchParams) | string): boolean { return v instanceof Map; }
console.log("URLSearchParams s", URLSearchParams_s_own(new URLSearchParams("a=1")), URLSearchParams_s_own("s"), URLSearchParams_s_other(new URLSearchParams("a=1")), URLSearchParams_s_other("s"));
function Headers_c_own(v: Headers): boolean { return v instanceof Headers; }
function Headers_c_other(v: Headers): boolean { return v instanceof Map; }
console.log("Headers c", Headers_c_own(new Headers()), Headers_c_other(new Headers()));
function Headers_n_own(v: (Headers) | null): boolean { return v instanceof Headers; }
function Headers_n_other(v: (Headers) | null): boolean { return v instanceof Map; }
console.log("Headers n", Headers_n_own(new Headers()), Headers_n_own(null), Headers_n_other(new Headers()), Headers_n_other(null));
function Headers_nu_own(v: (Headers) | null | undefined): boolean { return v instanceof Headers; }
function Headers_nu_other(v: (Headers) | null | undefined): boolean { return v instanceof Map; }
console.log("Headers nu", Headers_nu_own(new Headers()), Headers_nu_own(null), Headers_nu_own(undefined), Headers_nu_other(new Headers()), Headers_nu_other(null), Headers_nu_other(undefined));
function Headers_s_own(v: (Headers) | string): boolean { return v instanceof Headers; }
function Headers_s_other(v: (Headers) | string): boolean { return v instanceof Map; }
console.log("Headers s", Headers_s_own(new Headers()), Headers_s_own("s"), Headers_s_other(new Headers()), Headers_s_other("s"));
function Request_c_own(v: Request): boolean { return v instanceof Request; }
function Request_c_other(v: Request): boolean { return v instanceof Map; }
console.log("Request c", Request_c_own(new Request("http://a.b/")), Request_c_other(new Request("http://a.b/")));
function Request_n_own(v: (Request) | null): boolean { return v instanceof Request; }
function Request_n_other(v: (Request) | null): boolean { return v instanceof Map; }
console.log("Request n", Request_n_own(new Request("http://a.b/")), Request_n_own(null), Request_n_other(new Request("http://a.b/")), Request_n_other(null));
function Request_nu_own(v: (Request) | null | undefined): boolean { return v instanceof Request; }
function Request_nu_other(v: (Request) | null | undefined): boolean { return v instanceof Map; }
console.log("Request nu", Request_nu_own(new Request("http://a.b/")), Request_nu_own(null), Request_nu_own(undefined), Request_nu_other(new Request("http://a.b/")), Request_nu_other(null), Request_nu_other(undefined));
function Request_s_own(v: (Request) | string): boolean { return v instanceof Request; }
function Request_s_other(v: (Request) | string): boolean { return v instanceof Map; }
console.log("Request s", Request_s_own(new Request("http://a.b/")), Request_s_own("s"), Request_s_other(new Request("http://a.b/")), Request_s_other("s"));
function Response_c_own(v: Response): boolean { return v instanceof Response; }
function Response_c_other(v: Response): boolean { return v instanceof Map; }
console.log("Response c", Response_c_own(new Response("x")), Response_c_other(new Response("x")));
function Response_n_own(v: (Response) | null): boolean { return v instanceof Response; }
function Response_n_other(v: (Response) | null): boolean { return v instanceof Map; }
console.log("Response n", Response_n_own(new Response("x")), Response_n_own(null), Response_n_other(new Response("x")), Response_n_other(null));
function Response_nu_own(v: (Response) | null | undefined): boolean { return v instanceof Response; }
function Response_nu_other(v: (Response) | null | undefined): boolean { return v instanceof Map; }
console.log("Response nu", Response_nu_own(new Response("x")), Response_nu_own(null), Response_nu_own(undefined), Response_nu_other(new Response("x")), Response_nu_other(null), Response_nu_other(undefined));
function Response_s_own(v: (Response) | string): boolean { return v instanceof Response; }
function Response_s_other(v: (Response) | string): boolean { return v instanceof Map; }
console.log("Response s", Response_s_own(new Response("x")), Response_s_own("s"), Response_s_other(new Response("x")), Response_s_other("s"));
function FormData_c_own(v: FormData): boolean { return v instanceof FormData; }
function FormData_c_other(v: FormData): boolean { return v instanceof Map; }
console.log("FormData c", FormData_c_own(new FormData()), FormData_c_other(new FormData()));
function FormData_n_own(v: (FormData) | null): boolean { return v instanceof FormData; }
function FormData_n_other(v: (FormData) | null): boolean { return v instanceof Map; }
console.log("FormData n", FormData_n_own(new FormData()), FormData_n_own(null), FormData_n_other(new FormData()), FormData_n_other(null));
function FormData_nu_own(v: (FormData) | null | undefined): boolean { return v instanceof FormData; }
function FormData_nu_other(v: (FormData) | null | undefined): boolean { return v instanceof Map; }
console.log("FormData nu", FormData_nu_own(new FormData()), FormData_nu_own(null), FormData_nu_own(undefined), FormData_nu_other(new FormData()), FormData_nu_other(null), FormData_nu_other(undefined));
function FormData_s_own(v: (FormData) | string): boolean { return v instanceof FormData; }
function FormData_s_other(v: (FormData) | string): boolean { return v instanceof Map; }
console.log("FormData s", FormData_s_own(new FormData()), FormData_s_own("s"), FormData_s_other(new FormData()), FormData_s_other("s"));
function TextEncoder_c_own(v: TextEncoder): boolean { return v instanceof TextEncoder; }
function TextEncoder_c_other(v: TextEncoder): boolean { return v instanceof Map; }
console.log("TextEncoder c", TextEncoder_c_own(new TextEncoder()), TextEncoder_c_other(new TextEncoder()));
function TextEncoder_n_own(v: (TextEncoder) | null): boolean { return v instanceof TextEncoder; }
function TextEncoder_n_other(v: (TextEncoder) | null): boolean { return v instanceof Map; }
console.log("TextEncoder n", TextEncoder_n_own(new TextEncoder()), TextEncoder_n_own(null), TextEncoder_n_other(new TextEncoder()), TextEncoder_n_other(null));
function TextEncoder_nu_own(v: (TextEncoder) | null | undefined): boolean { return v instanceof TextEncoder; }
function TextEncoder_nu_other(v: (TextEncoder) | null | undefined): boolean { return v instanceof Map; }
console.log("TextEncoder nu", TextEncoder_nu_own(new TextEncoder()), TextEncoder_nu_own(null), TextEncoder_nu_own(undefined), TextEncoder_nu_other(new TextEncoder()), TextEncoder_nu_other(null), TextEncoder_nu_other(undefined));
function TextEncoder_s_own(v: (TextEncoder) | string): boolean { return v instanceof TextEncoder; }
function TextEncoder_s_other(v: (TextEncoder) | string): boolean { return v instanceof Map; }
console.log("TextEncoder s", TextEncoder_s_own(new TextEncoder()), TextEncoder_s_own("s"), TextEncoder_s_other(new TextEncoder()), TextEncoder_s_other("s"));
function TextDecoder_c_own(v: TextDecoder): boolean { return v instanceof TextDecoder; }
function TextDecoder_c_other(v: TextDecoder): boolean { return v instanceof Map; }
console.log("TextDecoder c", TextDecoder_c_own(new TextDecoder()), TextDecoder_c_other(new TextDecoder()));
function TextDecoder_n_own(v: (TextDecoder) | null): boolean { return v instanceof TextDecoder; }
function TextDecoder_n_other(v: (TextDecoder) | null): boolean { return v instanceof Map; }
console.log("TextDecoder n", TextDecoder_n_own(new TextDecoder()), TextDecoder_n_own(null), TextDecoder_n_other(new TextDecoder()), TextDecoder_n_other(null));
function TextDecoder_nu_own(v: (TextDecoder) | null | undefined): boolean { return v instanceof TextDecoder; }
function TextDecoder_nu_other(v: (TextDecoder) | null | undefined): boolean { return v instanceof Map; }
console.log("TextDecoder nu", TextDecoder_nu_own(new TextDecoder()), TextDecoder_nu_own(null), TextDecoder_nu_own(undefined), TextDecoder_nu_other(new TextDecoder()), TextDecoder_nu_other(null), TextDecoder_nu_other(undefined));
function TextDecoder_s_own(v: (TextDecoder) | string): boolean { return v instanceof TextDecoder; }
function TextDecoder_s_other(v: (TextDecoder) | string): boolean { return v instanceof Map; }
console.log("TextDecoder s", TextDecoder_s_own(new TextDecoder()), TextDecoder_s_own("s"), TextDecoder_s_other(new TextDecoder()), TextDecoder_s_other("s"));
function AbortController_c_own(v: AbortController): boolean { return v instanceof AbortController; }
function AbortController_c_other(v: AbortController): boolean { return v instanceof Map; }
console.log("AbortController c", AbortController_c_own(new AbortController()), AbortController_c_other(new AbortController()));
function AbortController_n_own(v: (AbortController) | null): boolean { return v instanceof AbortController; }
function AbortController_n_other(v: (AbortController) | null): boolean { return v instanceof Map; }
console.log("AbortController n", AbortController_n_own(new AbortController()), AbortController_n_own(null), AbortController_n_other(new AbortController()), AbortController_n_other(null));
function AbortController_nu_own(v: (AbortController) | null | undefined): boolean { return v instanceof AbortController; }
function AbortController_nu_other(v: (AbortController) | null | undefined): boolean { return v instanceof Map; }
console.log("AbortController nu", AbortController_nu_own(new AbortController()), AbortController_nu_own(null), AbortController_nu_own(undefined), AbortController_nu_other(new AbortController()), AbortController_nu_other(null), AbortController_nu_other(undefined));
function AbortController_s_own(v: (AbortController) | string): boolean { return v instanceof AbortController; }
function AbortController_s_other(v: (AbortController) | string): boolean { return v instanceof Map; }
console.log("AbortController s", AbortController_s_own(new AbortController()), AbortController_s_own("s"), AbortController_s_other(new AbortController()), AbortController_s_other("s"));
function AbortSignal_c_own(v: AbortSignal): boolean { return v instanceof AbortSignal; }
function AbortSignal_c_other(v: AbortSignal): boolean { return v instanceof Map; }
console.log("AbortSignal c", AbortSignal_c_own(new AbortController().signal), AbortSignal_c_other(new AbortController().signal));
function AbortSignal_n_own(v: (AbortSignal) | null): boolean { return v instanceof AbortSignal; }
function AbortSignal_n_other(v: (AbortSignal) | null): boolean { return v instanceof Map; }
console.log("AbortSignal n", AbortSignal_n_own(new AbortController().signal), AbortSignal_n_own(null), AbortSignal_n_other(new AbortController().signal), AbortSignal_n_other(null));
function AbortSignal_nu_own(v: (AbortSignal) | null | undefined): boolean { return v instanceof AbortSignal; }
function AbortSignal_nu_other(v: (AbortSignal) | null | undefined): boolean { return v instanceof Map; }
console.log("AbortSignal nu", AbortSignal_nu_own(new AbortController().signal), AbortSignal_nu_own(null), AbortSignal_nu_own(undefined), AbortSignal_nu_other(new AbortController().signal), AbortSignal_nu_other(null), AbortSignal_nu_other(undefined));
function AbortSignal_s_own(v: (AbortSignal) | string): boolean { return v instanceof AbortSignal; }
function AbortSignal_s_other(v: (AbortSignal) | string): boolean { return v instanceof Map; }
console.log("AbortSignal s", AbortSignal_s_own(new AbortController().signal), AbortSignal_s_own("s"), AbortSignal_s_other(new AbortController().signal), AbortSignal_s_other("s"));
function Blob_c_own(v: Blob): boolean { return v instanceof Blob; }
function Blob_c_other(v: Blob): boolean { return v instanceof Map; }
function Blob_c_base(v: Blob): boolean { return v instanceof File; }
console.log("Blob c", Blob_c_own(new Blob(["x"])), Blob_c_other(new Blob(["x"])), Blob_c_base(new Blob(["x"])));
function Blob_n_own(v: (Blob) | null): boolean { return v instanceof Blob; }
function Blob_n_other(v: (Blob) | null): boolean { return v instanceof Map; }
function Blob_n_base(v: (Blob) | null): boolean { return v instanceof File; }
console.log("Blob n", Blob_n_own(new Blob(["x"])), Blob_n_own(null), Blob_n_other(new Blob(["x"])), Blob_n_other(null), Blob_n_base(new Blob(["x"])), Blob_n_base(null));
function Blob_nu_own(v: (Blob) | null | undefined): boolean { return v instanceof Blob; }
function Blob_nu_other(v: (Blob) | null | undefined): boolean { return v instanceof Map; }
function Blob_nu_base(v: (Blob) | null | undefined): boolean { return v instanceof File; }
console.log("Blob nu", Blob_nu_own(new Blob(["x"])), Blob_nu_own(null), Blob_nu_own(undefined), Blob_nu_other(new Blob(["x"])), Blob_nu_other(null), Blob_nu_other(undefined), Blob_nu_base(new Blob(["x"])), Blob_nu_base(null), Blob_nu_base(undefined));
function Blob_s_own(v: (Blob) | string): boolean { return v instanceof Blob; }
function Blob_s_other(v: (Blob) | string): boolean { return v instanceof Map; }
function Blob_s_base(v: (Blob) | string): boolean { return v instanceof File; }
console.log("Blob s", Blob_s_own(new Blob(["x"])), Blob_s_own("s"), Blob_s_other(new Blob(["x"])), Blob_s_other("s"), Blob_s_base(new Blob(["x"])), Blob_s_base("s"));
function File_c_own(v: File): boolean { return v instanceof File; }
function File_c_other(v: File): boolean { return v instanceof Map; }
function File_c_base(v: File): boolean { return v instanceof Blob; }
console.log("File c", File_c_own(new File(["x"], "n")), File_c_other(new File(["x"], "n")), File_c_base(new File(["x"], "n")));
function File_n_own(v: (File) | null): boolean { return v instanceof File; }
function File_n_other(v: (File) | null): boolean { return v instanceof Map; }
function File_n_base(v: (File) | null): boolean { return v instanceof Blob; }
console.log("File n", File_n_own(new File(["x"], "n")), File_n_own(null), File_n_other(new File(["x"], "n")), File_n_other(null), File_n_base(new File(["x"], "n")), File_n_base(null));
function File_nu_own(v: (File) | null | undefined): boolean { return v instanceof File; }
function File_nu_other(v: (File) | null | undefined): boolean { return v instanceof Map; }
function File_nu_base(v: (File) | null | undefined): boolean { return v instanceof Blob; }
console.log("File nu", File_nu_own(new File(["x"], "n")), File_nu_own(null), File_nu_own(undefined), File_nu_other(new File(["x"], "n")), File_nu_other(null), File_nu_other(undefined), File_nu_base(new File(["x"], "n")), File_nu_base(null), File_nu_base(undefined));
function File_s_own(v: (File) | string): boolean { return v instanceof File; }
function File_s_other(v: (File) | string): boolean { return v instanceof Map; }
function File_s_base(v: (File) | string): boolean { return v instanceof Blob; }
console.log("File s", File_s_own(new File(["x"], "n")), File_s_own("s"), File_s_other(new File(["x"], "n")), File_s_other("s"), File_s_base(new File(["x"], "n")), File_s_base("s"));
function ArrayBuffer_c_own(v: ArrayBuffer): boolean { return v instanceof ArrayBuffer; }
function ArrayBuffer_c_other(v: ArrayBuffer): boolean { return v instanceof Map; }
function ArrayBuffer_c_base(v: ArrayBuffer): boolean { return v instanceof SharedArrayBuffer; }
console.log("ArrayBuffer c", ArrayBuffer_c_own(new ArrayBuffer(8)), ArrayBuffer_c_other(new ArrayBuffer(8)), ArrayBuffer_c_base(new ArrayBuffer(8)));
function ArrayBuffer_n_own(v: (ArrayBuffer) | null): boolean { return v instanceof ArrayBuffer; }
function ArrayBuffer_n_other(v: (ArrayBuffer) | null): boolean { return v instanceof Map; }
function ArrayBuffer_n_base(v: (ArrayBuffer) | null): boolean { return v instanceof SharedArrayBuffer; }
console.log("ArrayBuffer n", ArrayBuffer_n_own(new ArrayBuffer(8)), ArrayBuffer_n_own(null), ArrayBuffer_n_other(new ArrayBuffer(8)), ArrayBuffer_n_other(null), ArrayBuffer_n_base(new ArrayBuffer(8)), ArrayBuffer_n_base(null));
function ArrayBuffer_nu_own(v: (ArrayBuffer) | null | undefined): boolean { return v instanceof ArrayBuffer; }
function ArrayBuffer_nu_other(v: (ArrayBuffer) | null | undefined): boolean { return v instanceof Map; }
function ArrayBuffer_nu_base(v: (ArrayBuffer) | null | undefined): boolean { return v instanceof SharedArrayBuffer; }
console.log("ArrayBuffer nu", ArrayBuffer_nu_own(new ArrayBuffer(8)), ArrayBuffer_nu_own(null), ArrayBuffer_nu_own(undefined), ArrayBuffer_nu_other(new ArrayBuffer(8)), ArrayBuffer_nu_other(null), ArrayBuffer_nu_other(undefined), ArrayBuffer_nu_base(new ArrayBuffer(8)), ArrayBuffer_nu_base(null), ArrayBuffer_nu_base(undefined));
function ArrayBuffer_s_own(v: (ArrayBuffer) | string): boolean { return v instanceof ArrayBuffer; }
function ArrayBuffer_s_other(v: (ArrayBuffer) | string): boolean { return v instanceof Map; }
function ArrayBuffer_s_base(v: (ArrayBuffer) | string): boolean { return v instanceof SharedArrayBuffer; }
console.log("ArrayBuffer s", ArrayBuffer_s_own(new ArrayBuffer(8)), ArrayBuffer_s_own("s"), ArrayBuffer_s_other(new ArrayBuffer(8)), ArrayBuffer_s_other("s"), ArrayBuffer_s_base(new ArrayBuffer(8)), ArrayBuffer_s_base("s"));
function SharedArrayBuffer_c_own(v: SharedArrayBuffer): boolean { return v instanceof SharedArrayBuffer; }
function SharedArrayBuffer_c_other(v: SharedArrayBuffer): boolean { return v instanceof Map; }
console.log("SharedArrayBuffer c", SharedArrayBuffer_c_own(new SharedArrayBuffer(8)), SharedArrayBuffer_c_other(new SharedArrayBuffer(8)));
function SharedArrayBuffer_n_own(v: (SharedArrayBuffer) | null): boolean { return v instanceof SharedArrayBuffer; }
function SharedArrayBuffer_n_other(v: (SharedArrayBuffer) | null): boolean { return v instanceof Map; }
console.log("SharedArrayBuffer n", SharedArrayBuffer_n_own(new SharedArrayBuffer(8)), SharedArrayBuffer_n_own(null), SharedArrayBuffer_n_other(new SharedArrayBuffer(8)), SharedArrayBuffer_n_other(null));
function SharedArrayBuffer_nu_own(v: (SharedArrayBuffer) | null | undefined): boolean { return v instanceof SharedArrayBuffer; }
function SharedArrayBuffer_nu_other(v: (SharedArrayBuffer) | null | undefined): boolean { return v instanceof Map; }
console.log("SharedArrayBuffer nu", SharedArrayBuffer_nu_own(new SharedArrayBuffer(8)), SharedArrayBuffer_nu_own(null), SharedArrayBuffer_nu_own(undefined), SharedArrayBuffer_nu_other(new SharedArrayBuffer(8)), SharedArrayBuffer_nu_other(null), SharedArrayBuffer_nu_other(undefined));
function SharedArrayBuffer_s_own(v: (SharedArrayBuffer) | string): boolean { return v instanceof SharedArrayBuffer; }
function SharedArrayBuffer_s_other(v: (SharedArrayBuffer) | string): boolean { return v instanceof Map; }
console.log("SharedArrayBuffer s", SharedArrayBuffer_s_own(new SharedArrayBuffer(8)), SharedArrayBuffer_s_own("s"), SharedArrayBuffer_s_other(new SharedArrayBuffer(8)), SharedArrayBuffer_s_other("s"));
function DataView_c_own(v: DataView): boolean { return v instanceof DataView; }
function DataView_c_other(v: DataView): boolean { return v instanceof Map; }
console.log("DataView c", DataView_c_own(new DataView(new ArrayBuffer(8))), DataView_c_other(new DataView(new ArrayBuffer(8))));
function DataView_n_own(v: (DataView) | null): boolean { return v instanceof DataView; }
function DataView_n_other(v: (DataView) | null): boolean { return v instanceof Map; }
console.log("DataView n", DataView_n_own(new DataView(new ArrayBuffer(8))), DataView_n_own(null), DataView_n_other(new DataView(new ArrayBuffer(8))), DataView_n_other(null));
function DataView_nu_own(v: (DataView) | null | undefined): boolean { return v instanceof DataView; }
function DataView_nu_other(v: (DataView) | null | undefined): boolean { return v instanceof Map; }
console.log("DataView nu", DataView_nu_own(new DataView(new ArrayBuffer(8))), DataView_nu_own(null), DataView_nu_own(undefined), DataView_nu_other(new DataView(new ArrayBuffer(8))), DataView_nu_other(null), DataView_nu_other(undefined));
function DataView_s_own(v: (DataView) | string): boolean { return v instanceof DataView; }
function DataView_s_other(v: (DataView) | string): boolean { return v instanceof Map; }
console.log("DataView s", DataView_s_own(new DataView(new ArrayBuffer(8))), DataView_s_own("s"), DataView_s_other(new DataView(new ArrayBuffer(8))), DataView_s_other("s"));
function Uint8Array_c_own(v: Uint8Array): boolean { return v instanceof Uint8Array; }
function Uint8Array_c_other(v: Uint8Array): boolean { return v instanceof Map; }
function Uint8Array_c_base(v: Uint8Array): boolean { return v instanceof Int8Array; }
console.log("Uint8Array c", Uint8Array_c_own(new Uint8Array(2)), Uint8Array_c_other(new Uint8Array(2)), Uint8Array_c_base(new Uint8Array(2)));
function Uint8Array_n_own(v: (Uint8Array) | null): boolean { return v instanceof Uint8Array; }
function Uint8Array_n_other(v: (Uint8Array) | null): boolean { return v instanceof Map; }
function Uint8Array_n_base(v: (Uint8Array) | null): boolean { return v instanceof Int8Array; }
console.log("Uint8Array n", Uint8Array_n_own(new Uint8Array(2)), Uint8Array_n_own(null), Uint8Array_n_other(new Uint8Array(2)), Uint8Array_n_other(null), Uint8Array_n_base(new Uint8Array(2)), Uint8Array_n_base(null));
function Uint8Array_nu_own(v: (Uint8Array) | null | undefined): boolean { return v instanceof Uint8Array; }
function Uint8Array_nu_other(v: (Uint8Array) | null | undefined): boolean { return v instanceof Map; }
function Uint8Array_nu_base(v: (Uint8Array) | null | undefined): boolean { return v instanceof Int8Array; }
console.log("Uint8Array nu", Uint8Array_nu_own(new Uint8Array(2)), Uint8Array_nu_own(null), Uint8Array_nu_own(undefined), Uint8Array_nu_other(new Uint8Array(2)), Uint8Array_nu_other(null), Uint8Array_nu_other(undefined), Uint8Array_nu_base(new Uint8Array(2)), Uint8Array_nu_base(null), Uint8Array_nu_base(undefined));
function Uint8Array_s_own(v: (Uint8Array) | string): boolean { return v instanceof Uint8Array; }
function Uint8Array_s_other(v: (Uint8Array) | string): boolean { return v instanceof Map; }
function Uint8Array_s_base(v: (Uint8Array) | string): boolean { return v instanceof Int8Array; }
console.log("Uint8Array s", Uint8Array_s_own(new Uint8Array(2)), Uint8Array_s_own("s"), Uint8Array_s_other(new Uint8Array(2)), Uint8Array_s_other("s"), Uint8Array_s_base(new Uint8Array(2)), Uint8Array_s_base("s"));
function Int8Array_c_own(v: Int8Array): boolean { return v instanceof Int8Array; }
function Int8Array_c_other(v: Int8Array): boolean { return v instanceof Map; }
console.log("Int8Array c", Int8Array_c_own(new Int8Array(2)), Int8Array_c_other(new Int8Array(2)));
function Int8Array_n_own(v: (Int8Array) | null): boolean { return v instanceof Int8Array; }
function Int8Array_n_other(v: (Int8Array) | null): boolean { return v instanceof Map; }
console.log("Int8Array n", Int8Array_n_own(new Int8Array(2)), Int8Array_n_own(null), Int8Array_n_other(new Int8Array(2)), Int8Array_n_other(null));
function Int8Array_nu_own(v: (Int8Array) | null | undefined): boolean { return v instanceof Int8Array; }
function Int8Array_nu_other(v: (Int8Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Int8Array nu", Int8Array_nu_own(new Int8Array(2)), Int8Array_nu_own(null), Int8Array_nu_own(undefined), Int8Array_nu_other(new Int8Array(2)), Int8Array_nu_other(null), Int8Array_nu_other(undefined));
function Int8Array_s_own(v: (Int8Array) | string): boolean { return v instanceof Int8Array; }
function Int8Array_s_other(v: (Int8Array) | string): boolean { return v instanceof Map; }
console.log("Int8Array s", Int8Array_s_own(new Int8Array(2)), Int8Array_s_own("s"), Int8Array_s_other(new Int8Array(2)), Int8Array_s_other("s"));
function Uint8ClampedArray_c_own(v: Uint8ClampedArray): boolean { return v instanceof Uint8ClampedArray; }
function Uint8ClampedArray_c_other(v: Uint8ClampedArray): boolean { return v instanceof Map; }
console.log("Uint8ClampedArray c", Uint8ClampedArray_c_own(new Uint8ClampedArray(2)), Uint8ClampedArray_c_other(new Uint8ClampedArray(2)));
function Uint8ClampedArray_n_own(v: (Uint8ClampedArray) | null): boolean { return v instanceof Uint8ClampedArray; }
function Uint8ClampedArray_n_other(v: (Uint8ClampedArray) | null): boolean { return v instanceof Map; }
console.log("Uint8ClampedArray n", Uint8ClampedArray_n_own(new Uint8ClampedArray(2)), Uint8ClampedArray_n_own(null), Uint8ClampedArray_n_other(new Uint8ClampedArray(2)), Uint8ClampedArray_n_other(null));
function Uint8ClampedArray_nu_own(v: (Uint8ClampedArray) | null | undefined): boolean { return v instanceof Uint8ClampedArray; }
function Uint8ClampedArray_nu_other(v: (Uint8ClampedArray) | null | undefined): boolean { return v instanceof Map; }
console.log("Uint8ClampedArray nu", Uint8ClampedArray_nu_own(new Uint8ClampedArray(2)), Uint8ClampedArray_nu_own(null), Uint8ClampedArray_nu_own(undefined), Uint8ClampedArray_nu_other(new Uint8ClampedArray(2)), Uint8ClampedArray_nu_other(null), Uint8ClampedArray_nu_other(undefined));
function Uint8ClampedArray_s_own(v: (Uint8ClampedArray) | string): boolean { return v instanceof Uint8ClampedArray; }
function Uint8ClampedArray_s_other(v: (Uint8ClampedArray) | string): boolean { return v instanceof Map; }
console.log("Uint8ClampedArray s", Uint8ClampedArray_s_own(new Uint8ClampedArray(2)), Uint8ClampedArray_s_own("s"), Uint8ClampedArray_s_other(new Uint8ClampedArray(2)), Uint8ClampedArray_s_other("s"));
function Int16Array_c_own(v: Int16Array): boolean { return v instanceof Int16Array; }
function Int16Array_c_other(v: Int16Array): boolean { return v instanceof Map; }
console.log("Int16Array c", Int16Array_c_own(new Int16Array(2)), Int16Array_c_other(new Int16Array(2)));
function Int16Array_n_own(v: (Int16Array) | null): boolean { return v instanceof Int16Array; }
function Int16Array_n_other(v: (Int16Array) | null): boolean { return v instanceof Map; }
console.log("Int16Array n", Int16Array_n_own(new Int16Array(2)), Int16Array_n_own(null), Int16Array_n_other(new Int16Array(2)), Int16Array_n_other(null));
function Int16Array_nu_own(v: (Int16Array) | null | undefined): boolean { return v instanceof Int16Array; }
function Int16Array_nu_other(v: (Int16Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Int16Array nu", Int16Array_nu_own(new Int16Array(2)), Int16Array_nu_own(null), Int16Array_nu_own(undefined), Int16Array_nu_other(new Int16Array(2)), Int16Array_nu_other(null), Int16Array_nu_other(undefined));
function Int16Array_s_own(v: (Int16Array) | string): boolean { return v instanceof Int16Array; }
function Int16Array_s_other(v: (Int16Array) | string): boolean { return v instanceof Map; }
console.log("Int16Array s", Int16Array_s_own(new Int16Array(2)), Int16Array_s_own("s"), Int16Array_s_other(new Int16Array(2)), Int16Array_s_other("s"));
function Uint16Array_c_own(v: Uint16Array): boolean { return v instanceof Uint16Array; }
function Uint16Array_c_other(v: Uint16Array): boolean { return v instanceof Map; }
console.log("Uint16Array c", Uint16Array_c_own(new Uint16Array(2)), Uint16Array_c_other(new Uint16Array(2)));
function Uint16Array_n_own(v: (Uint16Array) | null): boolean { return v instanceof Uint16Array; }
function Uint16Array_n_other(v: (Uint16Array) | null): boolean { return v instanceof Map; }
console.log("Uint16Array n", Uint16Array_n_own(new Uint16Array(2)), Uint16Array_n_own(null), Uint16Array_n_other(new Uint16Array(2)), Uint16Array_n_other(null));
function Uint16Array_nu_own(v: (Uint16Array) | null | undefined): boolean { return v instanceof Uint16Array; }
function Uint16Array_nu_other(v: (Uint16Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Uint16Array nu", Uint16Array_nu_own(new Uint16Array(2)), Uint16Array_nu_own(null), Uint16Array_nu_own(undefined), Uint16Array_nu_other(new Uint16Array(2)), Uint16Array_nu_other(null), Uint16Array_nu_other(undefined));
function Uint16Array_s_own(v: (Uint16Array) | string): boolean { return v instanceof Uint16Array; }
function Uint16Array_s_other(v: (Uint16Array) | string): boolean { return v instanceof Map; }
console.log("Uint16Array s", Uint16Array_s_own(new Uint16Array(2)), Uint16Array_s_own("s"), Uint16Array_s_other(new Uint16Array(2)), Uint16Array_s_other("s"));
function Int32Array_c_own(v: Int32Array): boolean { return v instanceof Int32Array; }
function Int32Array_c_other(v: Int32Array): boolean { return v instanceof Map; }
console.log("Int32Array c", Int32Array_c_own(new Int32Array(2)), Int32Array_c_other(new Int32Array(2)));
function Int32Array_n_own(v: (Int32Array) | null): boolean { return v instanceof Int32Array; }
function Int32Array_n_other(v: (Int32Array) | null): boolean { return v instanceof Map; }
console.log("Int32Array n", Int32Array_n_own(new Int32Array(2)), Int32Array_n_own(null), Int32Array_n_other(new Int32Array(2)), Int32Array_n_other(null));
function Int32Array_nu_own(v: (Int32Array) | null | undefined): boolean { return v instanceof Int32Array; }
function Int32Array_nu_other(v: (Int32Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Int32Array nu", Int32Array_nu_own(new Int32Array(2)), Int32Array_nu_own(null), Int32Array_nu_own(undefined), Int32Array_nu_other(new Int32Array(2)), Int32Array_nu_other(null), Int32Array_nu_other(undefined));
function Int32Array_s_own(v: (Int32Array) | string): boolean { return v instanceof Int32Array; }
function Int32Array_s_other(v: (Int32Array) | string): boolean { return v instanceof Map; }
console.log("Int32Array s", Int32Array_s_own(new Int32Array(2)), Int32Array_s_own("s"), Int32Array_s_other(new Int32Array(2)), Int32Array_s_other("s"));
function Uint32Array_c_own(v: Uint32Array): boolean { return v instanceof Uint32Array; }
function Uint32Array_c_other(v: Uint32Array): boolean { return v instanceof Map; }
console.log("Uint32Array c", Uint32Array_c_own(new Uint32Array(2)), Uint32Array_c_other(new Uint32Array(2)));
function Uint32Array_n_own(v: (Uint32Array) | null): boolean { return v instanceof Uint32Array; }
function Uint32Array_n_other(v: (Uint32Array) | null): boolean { return v instanceof Map; }
console.log("Uint32Array n", Uint32Array_n_own(new Uint32Array(2)), Uint32Array_n_own(null), Uint32Array_n_other(new Uint32Array(2)), Uint32Array_n_other(null));
function Uint32Array_nu_own(v: (Uint32Array) | null | undefined): boolean { return v instanceof Uint32Array; }
function Uint32Array_nu_other(v: (Uint32Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Uint32Array nu", Uint32Array_nu_own(new Uint32Array(2)), Uint32Array_nu_own(null), Uint32Array_nu_own(undefined), Uint32Array_nu_other(new Uint32Array(2)), Uint32Array_nu_other(null), Uint32Array_nu_other(undefined));
function Uint32Array_s_own(v: (Uint32Array) | string): boolean { return v instanceof Uint32Array; }
function Uint32Array_s_other(v: (Uint32Array) | string): boolean { return v instanceof Map; }
console.log("Uint32Array s", Uint32Array_s_own(new Uint32Array(2)), Uint32Array_s_own("s"), Uint32Array_s_other(new Uint32Array(2)), Uint32Array_s_other("s"));
function Float32Array_c_own(v: Float32Array): boolean { return v instanceof Float32Array; }
function Float32Array_c_other(v: Float32Array): boolean { return v instanceof Map; }
console.log("Float32Array c", Float32Array_c_own(new Float32Array(2)), Float32Array_c_other(new Float32Array(2)));
function Float32Array_n_own(v: (Float32Array) | null): boolean { return v instanceof Float32Array; }
function Float32Array_n_other(v: (Float32Array) | null): boolean { return v instanceof Map; }
console.log("Float32Array n", Float32Array_n_own(new Float32Array(2)), Float32Array_n_own(null), Float32Array_n_other(new Float32Array(2)), Float32Array_n_other(null));
function Float32Array_nu_own(v: (Float32Array) | null | undefined): boolean { return v instanceof Float32Array; }
function Float32Array_nu_other(v: (Float32Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Float32Array nu", Float32Array_nu_own(new Float32Array(2)), Float32Array_nu_own(null), Float32Array_nu_own(undefined), Float32Array_nu_other(new Float32Array(2)), Float32Array_nu_other(null), Float32Array_nu_other(undefined));
function Float32Array_s_own(v: (Float32Array) | string): boolean { return v instanceof Float32Array; }
function Float32Array_s_other(v: (Float32Array) | string): boolean { return v instanceof Map; }
console.log("Float32Array s", Float32Array_s_own(new Float32Array(2)), Float32Array_s_own("s"), Float32Array_s_other(new Float32Array(2)), Float32Array_s_other("s"));
function Float64Array_c_own(v: Float64Array): boolean { return v instanceof Float64Array; }
function Float64Array_c_other(v: Float64Array): boolean { return v instanceof Map; }
console.log("Float64Array c", Float64Array_c_own(new Float64Array(2)), Float64Array_c_other(new Float64Array(2)));
function Float64Array_n_own(v: (Float64Array) | null): boolean { return v instanceof Float64Array; }
function Float64Array_n_other(v: (Float64Array) | null): boolean { return v instanceof Map; }
console.log("Float64Array n", Float64Array_n_own(new Float64Array(2)), Float64Array_n_own(null), Float64Array_n_other(new Float64Array(2)), Float64Array_n_other(null));
function Float64Array_nu_own(v: (Float64Array) | null | undefined): boolean { return v instanceof Float64Array; }
function Float64Array_nu_other(v: (Float64Array) | null | undefined): boolean { return v instanceof Map; }
console.log("Float64Array nu", Float64Array_nu_own(new Float64Array(2)), Float64Array_nu_own(null), Float64Array_nu_own(undefined), Float64Array_nu_other(new Float64Array(2)), Float64Array_nu_other(null), Float64Array_nu_other(undefined));
function Float64Array_s_own(v: (Float64Array) | string): boolean { return v instanceof Float64Array; }
function Float64Array_s_other(v: (Float64Array) | string): boolean { return v instanceof Map; }
console.log("Float64Array s", Float64Array_s_own(new Float64Array(2)), Float64Array_s_own("s"), Float64Array_s_other(new Float64Array(2)), Float64Array_s_other("s"));
function BigInt64Array_c_own(v: BigInt64Array): boolean { return v instanceof BigInt64Array; }
function BigInt64Array_c_other(v: BigInt64Array): boolean { return v instanceof Map; }
console.log("BigInt64Array c", BigInt64Array_c_own(new BigInt64Array(2)), BigInt64Array_c_other(new BigInt64Array(2)));
function BigInt64Array_n_own(v: (BigInt64Array) | null): boolean { return v instanceof BigInt64Array; }
function BigInt64Array_n_other(v: (BigInt64Array) | null): boolean { return v instanceof Map; }
console.log("BigInt64Array n", BigInt64Array_n_own(new BigInt64Array(2)), BigInt64Array_n_own(null), BigInt64Array_n_other(new BigInt64Array(2)), BigInt64Array_n_other(null));
function BigInt64Array_nu_own(v: (BigInt64Array) | null | undefined): boolean { return v instanceof BigInt64Array; }
function BigInt64Array_nu_other(v: (BigInt64Array) | null | undefined): boolean { return v instanceof Map; }
console.log("BigInt64Array nu", BigInt64Array_nu_own(new BigInt64Array(2)), BigInt64Array_nu_own(null), BigInt64Array_nu_own(undefined), BigInt64Array_nu_other(new BigInt64Array(2)), BigInt64Array_nu_other(null), BigInt64Array_nu_other(undefined));
function BigInt64Array_s_own(v: (BigInt64Array) | string): boolean { return v instanceof BigInt64Array; }
function BigInt64Array_s_other(v: (BigInt64Array) | string): boolean { return v instanceof Map; }
console.log("BigInt64Array s", BigInt64Array_s_own(new BigInt64Array(2)), BigInt64Array_s_own("s"), BigInt64Array_s_other(new BigInt64Array(2)), BigInt64Array_s_other("s"));
function BigUint64Array_c_own(v: BigUint64Array): boolean { return v instanceof BigUint64Array; }
function BigUint64Array_c_other(v: BigUint64Array): boolean { return v instanceof Map; }
console.log("BigUint64Array c", BigUint64Array_c_own(new BigUint64Array(2)), BigUint64Array_c_other(new BigUint64Array(2)));
function BigUint64Array_n_own(v: (BigUint64Array) | null): boolean { return v instanceof BigUint64Array; }
function BigUint64Array_n_other(v: (BigUint64Array) | null): boolean { return v instanceof Map; }
console.log("BigUint64Array n", BigUint64Array_n_own(new BigUint64Array(2)), BigUint64Array_n_own(null), BigUint64Array_n_other(new BigUint64Array(2)), BigUint64Array_n_other(null));
function BigUint64Array_nu_own(v: (BigUint64Array) | null | undefined): boolean { return v instanceof BigUint64Array; }
function BigUint64Array_nu_other(v: (BigUint64Array) | null | undefined): boolean { return v instanceof Map; }
console.log("BigUint64Array nu", BigUint64Array_nu_own(new BigUint64Array(2)), BigUint64Array_nu_own(null), BigUint64Array_nu_own(undefined), BigUint64Array_nu_other(new BigUint64Array(2)), BigUint64Array_nu_other(null), BigUint64Array_nu_other(undefined));
function BigUint64Array_s_own(v: (BigUint64Array) | string): boolean { return v instanceof BigUint64Array; }
function BigUint64Array_s_other(v: (BigUint64Array) | string): boolean { return v instanceof Map; }
console.log("BigUint64Array s", BigUint64Array_s_own(new BigUint64Array(2)), BigUint64Array_s_own("s"), BigUint64Array_s_other(new BigUint64Array(2)), BigUint64Array_s_other("s"));
function Array_c_own(v: number[]): boolean { return v instanceof Array; }
console.log("Array c", Array_c_own([1]));
function Array_n_own(v: (number[]) | null): boolean { return v instanceof Array; }
console.log("Array n", Array_n_own([1]), Array_n_own(null));
function Array_nu_own(v: (number[]) | null | undefined): boolean { return v instanceof Array; }
console.log("Array nu", Array_nu_own([1]), Array_nu_own(null), Array_nu_own(undefined));
function Array_s_own(v: (number[]) | string): boolean { return v instanceof Array; }
function Array_s_other(v: (number[]) | string): boolean { return v instanceof Map; }
console.log("Array s", Array_s_own([1]), Array_s_own("s"), Array_s_other([1]), Array_s_other("s"));
function Function_s_other(v: (() => number) | string): boolean { return v instanceof Map; }
console.log("Function s", Function_s_other(() => 1), Function_s_other("s"));
function Shape_c_own(v: Shape): boolean { return v instanceof Shape; }
function Shape_c_other(v: Shape): boolean { return v instanceof Map; }
function Shape_c_base(v: Shape): boolean { return v instanceof Square; }
console.log("Shape c", Shape_c_own(new Shape()), Shape_c_other(new Shape()), Shape_c_base(new Shape()));
function Shape_n_own(v: (Shape) | null): boolean { return v instanceof Shape; }
function Shape_n_other(v: (Shape) | null): boolean { return v instanceof Map; }
function Shape_n_base(v: (Shape) | null): boolean { return v instanceof Square; }
console.log("Shape n", Shape_n_own(new Shape()), Shape_n_own(null), Shape_n_other(new Shape()), Shape_n_other(null), Shape_n_base(new Shape()), Shape_n_base(null));
function Shape_nu_own(v: (Shape) | null | undefined): boolean { return v instanceof Shape; }
function Shape_nu_other(v: (Shape) | null | undefined): boolean { return v instanceof Map; }
function Shape_nu_base(v: (Shape) | null | undefined): boolean { return v instanceof Square; }
console.log("Shape nu", Shape_nu_own(new Shape()), Shape_nu_own(null), Shape_nu_own(undefined), Shape_nu_other(new Shape()), Shape_nu_other(null), Shape_nu_other(undefined), Shape_nu_base(new Shape()), Shape_nu_base(null), Shape_nu_base(undefined));
function Shape_s_own(v: (Shape) | string): boolean { return v instanceof Shape; }
function Shape_s_other(v: (Shape) | string): boolean { return v instanceof Map; }
function Shape_s_base(v: (Shape) | string): boolean { return v instanceof Square; }
console.log("Shape s", Shape_s_own(new Shape()), Shape_s_own("s"), Shape_s_other(new Shape()), Shape_s_other("s"), Shape_s_base(new Shape()), Shape_s_base("s"));
function Square_c_own(v: Square): boolean { return v instanceof Square; }
function Square_c_other(v: Square): boolean { return v instanceof Map; }
function Square_c_base(v: Square): boolean { return v instanceof Shape; }
console.log("Square c", Square_c_own(new Square()), Square_c_other(new Square()), Square_c_base(new Square()));
function Square_n_own(v: (Square) | null): boolean { return v instanceof Square; }
function Square_n_other(v: (Square) | null): boolean { return v instanceof Map; }
function Square_n_base(v: (Square) | null): boolean { return v instanceof Shape; }
console.log("Square n", Square_n_own(new Square()), Square_n_own(null), Square_n_other(new Square()), Square_n_other(null), Square_n_base(new Square()), Square_n_base(null));
function Square_nu_own(v: (Square) | null | undefined): boolean { return v instanceof Square; }
function Square_nu_other(v: (Square) | null | undefined): boolean { return v instanceof Map; }
function Square_nu_base(v: (Square) | null | undefined): boolean { return v instanceof Shape; }
console.log("Square nu", Square_nu_own(new Square()), Square_nu_own(null), Square_nu_own(undefined), Square_nu_other(new Square()), Square_nu_other(null), Square_nu_other(undefined), Square_nu_base(new Square()), Square_nu_base(null), Square_nu_base(undefined));
function Square_s_own(v: (Square) | string): boolean { return v instanceof Square; }
function Square_s_other(v: (Square) | string): boolean { return v instanceof Map; }
function Square_s_base(v: (Square) | string): boolean { return v instanceof Shape; }
console.log("Square s", Square_s_own(new Square()), Square_s_own("s"), Square_s_other(new Square()), Square_s_other("s"), Square_s_base(new Square()), Square_s_base("s"));
function ErrorTypeError_c_own(v: Error): boolean { return v instanceof TypeError; }
console.log("ErrorTypeError c", ErrorTypeError_c_own(new TypeError("x")));
function ErrorTypeError_n_own(v: (Error) | null): boolean { return v instanceof TypeError; }
console.log("ErrorTypeError n", ErrorTypeError_n_own(new TypeError("x")), ErrorTypeError_n_own(null));
function ErrorTypeError_nu_own(v: (Error) | null | undefined): boolean { return v instanceof TypeError; }
console.log("ErrorTypeError nu", ErrorTypeError_nu_own(new TypeError("x")), ErrorTypeError_nu_own(null), ErrorTypeError_nu_own(undefined));
function ErrorTypeError_s_own(v: (Error) | string): boolean { return v instanceof TypeError; }
console.log("ErrorTypeError s", ErrorTypeError_s_own(new TypeError("x")), ErrorTypeError_s_own("s"));
function ErrorRange_c_own(v: Error): boolean { return v instanceof RangeError; }
console.log("ErrorRange c", ErrorRange_c_own(new TypeError("x")));
function ErrorRange_n_own(v: (Error) | null): boolean { return v instanceof RangeError; }
console.log("ErrorRange n", ErrorRange_n_own(new TypeError("x")), ErrorRange_n_own(null));
function ErrorRange_nu_own(v: (Error) | null | undefined): boolean { return v instanceof RangeError; }
console.log("ErrorRange nu", ErrorRange_nu_own(new TypeError("x")), ErrorRange_nu_own(null), ErrorRange_nu_own(undefined));
function ErrorRange_s_own(v: (Error) | string): boolean { return v instanceof RangeError; }
console.log("ErrorRange s", ErrorRange_s_own(new TypeError("x")), ErrorRange_s_own("s"));
function ErrorFailure_c_own(v: Error): boolean { return v instanceof Failure; }
console.log("ErrorFailure c", ErrorFailure_c_own(new Failure("x")));
function ErrorFailure_n_own(v: (Error) | null): boolean { return v instanceof Failure; }
console.log("ErrorFailure n", ErrorFailure_n_own(new Failure("x")), ErrorFailure_n_own(null));
function ErrorFailure_nu_own(v: (Error) | null | undefined): boolean { return v instanceof Failure; }
console.log("ErrorFailure nu", ErrorFailure_nu_own(new Failure("x")), ErrorFailure_nu_own(null), ErrorFailure_nu_own(undefined));
function ErrorFailure_s_own(v: (Error) | string): boolean { return v instanceof Failure; }
console.log("ErrorFailure s", ErrorFailure_s_own(new Failure("x")), ErrorFailure_s_own("s"));
function ErrorDOM_c_own(v: Error): boolean { return v instanceof DOMException; }
console.log("ErrorDOM c", ErrorDOM_c_own(new DOMException("x")));
function ErrorDOM_n_own(v: (Error) | null): boolean { return v instanceof DOMException; }
console.log("ErrorDOM n", ErrorDOM_n_own(new DOMException("x")), ErrorDOM_n_own(null));
function ErrorDOM_nu_own(v: (Error) | null | undefined): boolean { return v instanceof DOMException; }
console.log("ErrorDOM nu", ErrorDOM_nu_own(new DOMException("x")), ErrorDOM_nu_own(null), ErrorDOM_nu_own(undefined));
function ErrorDOM_s_own(v: (Error) | string): boolean { return v instanceof DOMException; }
console.log("ErrorDOM s", ErrorDOM_s_own(new DOMException("x")), ErrorDOM_s_own("s"));
function BlobFile_c_own(v: Blob): boolean { return v instanceof File; }
console.log("BlobFile c", BlobFile_c_own(new File(["x"], "n")));
function BlobFile_n_own(v: (Blob) | null): boolean { return v instanceof File; }
console.log("BlobFile n", BlobFile_n_own(new File(["x"], "n")), BlobFile_n_own(null));
function BlobFile_nu_own(v: (Blob) | null | undefined): boolean { return v instanceof File; }
console.log("BlobFile nu", BlobFile_nu_own(new File(["x"], "n")), BlobFile_nu_own(null), BlobFile_nu_own(undefined));
function BlobFile_s_own(v: (Blob) | string): boolean { return v instanceof File; }
console.log("BlobFile s", BlobFile_s_own(new File(["x"], "n")), BlobFile_s_own("s"));
function ShapeSquare_c_own(v: Shape): boolean { return v instanceof Square; }
console.log("ShapeSquare c", ShapeSquare_c_own(new Square()));
function ShapeSquare_n_own(v: (Shape) | null): boolean { return v instanceof Square; }
console.log("ShapeSquare n", ShapeSquare_n_own(new Square()), ShapeSquare_n_own(null));
function ShapeSquare_nu_own(v: (Shape) | null | undefined): boolean { return v instanceof Square; }
console.log("ShapeSquare nu", ShapeSquare_nu_own(new Square()), ShapeSquare_nu_own(null), ShapeSquare_nu_own(undefined));
function ShapeSquare_s_own(v: (Shape) | string): boolean { return v instanceof Square; }
console.log("ShapeSquare s", ShapeSquare_s_own(new Square()), ShapeSquare_s_own("s"));
function FailureError_c_own(v: Failure): boolean { return v instanceof Error; }
console.log("FailureError c", FailureError_c_own(new Failure("x")));
function FailureError_n_own(v: (Failure) | null): boolean { return v instanceof Error; }
console.log("FailureError n", FailureError_n_own(new Failure("x")), FailureError_n_own(null));
function FailureError_nu_own(v: (Failure) | null | undefined): boolean { return v instanceof Error; }
console.log("FailureError nu", FailureError_nu_own(new Failure("x")), FailureError_nu_own(null), FailureError_nu_own(undefined));
function FailureError_s_own(v: (Failure) | string): boolean { return v instanceof Error; }
console.log("FailureError s", FailureError_s_own(new Failure("x")), FailureError_s_own("s"));
function RegistryMap_c_own(v: Registry): boolean { return v instanceof Map; }
console.log("RegistryMap c", RegistryMap_c_own(new Registry()));
function RegistryMap_n_own(v: (Registry) | null): boolean { return v instanceof Map; }
console.log("RegistryMap n", RegistryMap_n_own(new Registry()), RegistryMap_n_own(null));
function RegistryMap_nu_own(v: (Registry) | null | undefined): boolean { return v instanceof Map; }
console.log("RegistryMap nu", RegistryMap_nu_own(new Registry()), RegistryMap_nu_own(null), RegistryMap_nu_own(undefined));
function RegistryMap_s_own(v: (Registry) | string): boolean { return v instanceof Map; }
console.log("RegistryMap s", RegistryMap_s_own(new Registry()), RegistryMap_s_own("s"));

// A type that settles the answer still leaves the operand to be evaluated.
let calls = 0;
function get<T>(value: T): T {
  calls += 1;
  return value;
}
console.log(get([1]) instanceof Array, get(new Date(0)) instanceof Date, get(Promise.resolve(1)) instanceof Promise);
console.log(Array.isArray(get([1])), Array.isArray(get("a")), get(/a/) instanceof RegExp, calls);

// One arm is a type parameter: the value says which class it is.
function isDate<T>(value: T | string): boolean {
  return value instanceof Date;
}
console.log(isDate(new Date(0)), isDate("s"), isDate(1));
