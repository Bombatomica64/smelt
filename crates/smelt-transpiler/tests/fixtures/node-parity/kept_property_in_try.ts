interface Own { count: number } interface Wide { count: number | string }
function wide(w: Wide): void { w.count = "six"; }
const p: Own = { count: 1 }; wide(p);
function show(x: unknown): void { console.log("fn", x); }
try { console.log("own dot", p.count); } catch (e) { console.log("own throws", e instanceof TypeError); }
try { show(p.count); } catch (e) { console.log("show throws", e instanceof TypeError); }
try { console.log("str", String(p.count), `${p.count}`); } catch (e) { console.log("str throws", e instanceof TypeError); }
try { console.log("typeof", typeof p.count); } catch (e) { console.log("typeof throws", e instanceof TypeError); }
try { console.log("json", JSON.stringify(p.count)); } catch (e) { console.log("json throws", e instanceof TypeError); }
try { const u: unknown = p.count; console.log("u", u); } catch (e) { console.log("u throws", e instanceof TypeError); }
try { const u: number | string = p.count; console.log("w", u); } catch (e) { console.log("w throws", e instanceof TypeError); }
