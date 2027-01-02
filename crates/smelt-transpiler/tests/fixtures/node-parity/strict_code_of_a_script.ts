function tried(act: () => boolean): void {
  try { console.log(act()); } catch (error) { console.log((error as Error).name); }
}
const s: any = new String("ab");
function loose() { return delete s[0]; }
function strict() { "use strict"; const inner = () => delete s[0]; return inner(); }
class Box { static drop() { return delete s[0]; } }
tried(loose); tried(strict); tried(() => Box.drop()); tried(() => { "use strict"; return delete s.length; }); tried(() => delete s.length);
const none = (): Response => new Response(null, { status: 204 });
console.log(none().status, s.length);
console.log(s.length);
