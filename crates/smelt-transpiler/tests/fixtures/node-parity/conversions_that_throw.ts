class T { toString(): string { throw new RangeError("own"); } }
const t = new T(); const u: unknown = t; const a: any[] = [t];
try { console.log(`${u}`); } catch (e) { console.log("1", (e as Error).message); }
try { console.log("x" + (u as any)); } catch (e) { console.log("2", (e as Error).message); }
try { console.log(String(u)); } catch (e) { console.log("3", (e as Error).message); }
try { console.log(a.join()); } catch (e) { console.log("4", (e as Error).message); }
try { console.log(`${a}`); } catch (e) { console.log("5", (e as Error).message); }
try { console.log(Number(u)); } catch (e) { console.log("6", (e as Error).message); }
try { console.log(`${t}`); } catch (e) { console.log("7", (e as Error).message); }
const mixed: (T | string)[] = ["s", t]; const maybe: (T | undefined)[] = [undefined, t];
for (const m of mixed) { try { console.log(`${m}`); } catch (e) { console.log("8", (e as Error).message); } }
for (const m of maybe) { try { console.log("x" + m); } catch (e) { console.log("9", (e as Error).message); } }
try { console.log([t].join("-")); } catch (e) { console.log("10", (e as Error).message); }
