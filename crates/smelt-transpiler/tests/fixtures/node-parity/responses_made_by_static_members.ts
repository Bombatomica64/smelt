function told(make: () => Response): void {
  try { const r = make(); console.log(r.status, r.statusText, r.type, r.url, r.redirected, r.ok, [...r.headers]); }
  catch (error) { console.log((error as Error).name, (error as Error).message); }
}
interface Row { a: number; b?: string }
const row: Row = { a: 1 };
told(() => Response.json(row));
told(() => Response.json([1], { status: 404, statusText: "no", headers: { "X-A": "1" } }));
told(() => Response.json(1, { headers: { "content-type": "text/x" } }));
told(() => Response.json(undefined));
told(() => Response.json({}, { status: 204 }));
told(() => Response.json({}, { status: 100 }));
told(() => Response.json({}, { status: 700 }));
told(() => Response.redirect("http://a"));
told(() => Response.redirect("http://a/é?x=ü", 301));
told(() => Response.redirect("/rel"));
told(() => Response.redirect("http://a", 200));
told(() => Response.redirect(new URL("http://b/c"), 308));
told(() => Response.error());
told(() => new Response("x", { status: 204 }));
told(() => new Response(null, { status: 204 }));
told(() => new Response("", { status: 100 }));
function tried(change: () => void): void {
  try { change(); console.log("ok"); } catch (error) { console.log((error as Error).name, (error as Error).message); }
}
tried(() => Response.redirect("http://a").headers.set("a", "b"));
tried(() => Response.error().headers.append("a", "b"));
tried(() => Response.json(1).headers.set("a", "b"));
tried(() => Response.error().clone().headers.delete("x"));
tried(() => new Response("", { headers: Response.redirect("http://a").headers }).headers.set("a", "b"));
const cookies = new Headers([["cookie", "a=1"], ["cookie", "b=2"], ["Cookie", "c"], ["x", "1"], ["x", "2"]]);
console.log(cookies.get("cookie"), [...cookies], cookies);
async function read(): Promise<void> {
  const r = Response.json(row);
  console.log(await r.clone().json(), r.clone().type, r, Response.error());
  console.log(Response.error().body, Response.redirect("http://a").body, await Response.json("é").text());
  const wide: unknown = r;
  if (wide instanceof Response) console.log(wide.type, wide.url === "", wide.redirected);
  const any: any = r;
  console.log(any.type, any.url === "", any.redirected);
  const maybe: Response | undefined = [r].pop();
  console.log(maybe?.type, maybe?.redirected, maybe?.url);
  const either: Response | { url: string } = row.a > 0 ? r : { url: "x" };
  console.log(either.url === "");
}
console.log(["a", "b"].map((x) => Response.json(x).status));
read();
const sealed = Response.redirect("http://a").headers; let kept = 0;
try { sealed.set("a", "b"); } catch { kept += 1; }
try { sealed.append("a", "b"); } catch { kept += 1; }
try { sealed.delete("location"); } catch { kept += 1; }
try { Response.redirect("/rel"); } catch { kept += 1; }
try { new Response("x", { status: 1 }); } catch { kept += 1; }
console.log(kept, sealed.get("location"));
for (const status of [204, 99, 600, 201]) {
  try { console.log(new Response("x", { status }).status); } catch (error) { console.log((error as Error).name); }
}
try { new Response("x", { status: 204 }); } catch (error) { console.log((error as Error).name); }
try { new Response("x", { status: 42 }); } catch (error) { console.log((error as Error).name); }
