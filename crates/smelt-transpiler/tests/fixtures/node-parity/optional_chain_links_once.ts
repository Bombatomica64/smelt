class S { hits = 0; state = "idle"; on(n: string): S { this.hits++; return this; } dial(): S { this.state = "open"; return this; } }
function pick(ok: boolean): S | undefined { return ok ? new S() : undefined; }
let link: S | undefined = pick(true);
console.log(link?.on("d")?.dial().state);
console.log(link?.on("e").dial().state);
console.log(link?.on("f")?.dial().on("g")?.state.length);
console.log(link?.hits);
