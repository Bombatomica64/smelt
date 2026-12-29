// Which slots typed as a union of string literals could be an enum. usage: census.cjs <typescript dir> <name> <tsconfig|files...>
const [,, tsdir, name, ...rest] = process.argv; const ts = require(tsdir); const path = require('path');
let files = rest, options = {strict:true, target:99, module:99, moduleResolution:100, skipLibCheck:true, noEmit:true};
if (rest[0].endsWith('.json')) { const c = ts.parseJsonConfigFileContent(ts.readConfigFile(rest[0], ts.sys.readFile).config, ts.sys, path.dirname(rest[0]));
  files = c.fileNames; options = {...c.options, noEmit:true, skipLibCheck:true}; }
files = files.filter(f => !/\.(test|spec|bench|test-d)\.|\/(__tests__|tests?|benchmarks?|docs)\//.test(f.replace(/.*compat-repos/, '')) );
const p = ts.createProgram(files, options), ck = p.getTypeChecker(), F = ts.TypeFlags;
const own = f => !f.isDeclarationFile && !/node_modules/.test(f.fileName);
const absent = F.Undefined|F.Null|F.Void;
function set(t) { const a = t.isUnion() ? t.types : [t]; const l = a.filter(x => !(x.flags & absent)); 
  return l.length && l.every(x => x.flags & F.StringLiteral) ? new Set(l.map(x => x.value)) : null; }
function mixed(t) { if (!t.isUnion()) return false; const l = t.types.filter(x => !(x.flags & (absent|F.BooleanLiteral)));
  const s = l.filter(x => x.flags & F.StringLiteral); return s.length > 0 && s.length < t.types.filter(x => !(x.flags & absent)).length; }
const slots = new Map(), elems = new Set(), mixedSlots = new Set(), defs = new Map(); let generic = new Set();
const exportedFn = d => { for (let n = d; n; n = n.parent) { if (n.modifiers?.some(m => m.kind === ts.SyntaxKind.ExportKeyword)) return true; if (ts.isBlock(n)) return false; } return false; };
const at = n => { const s = n.getSourceFile(); return path.basename(s.fileName)+':'+(s.getLineAndCharacterOfPosition(n.getStart()).line+1); };
function slot(d, t, what) { if (!d || !own(d.getSourceFile())) return null; if (slots.has(d)) return d;
  const s = set(t); if (!s) { if (mixed(t)) mixedSlots.add(d); if (ck.isArrayType?.(t) && set(ck.getTypeArguments(t)[0])) elems.add(d);
    if (t.flags & F.TypeParameter && ck.getBaseConstraintOfType(t) && set(ck.getBaseConstraintOfType(t))) generic.add(d); return null; }
  slots.set(d, {set:s, what, exported: what !== 'local' && exportedFn(d)}); return d; }
const declared = d => ck.getTypeOfSymbol(ck.getSymbolAtLocation(d.name) ?? d.symbol);
function returns(d) { const g = ck.getSignatureFromDeclaration(d); let t = g && ck.getReturnTypeOfSignature(g); const pr = t && ck.getPromisedTypeOfPromise?.(t); return pr || t; }
function visitDecl(n) {
  if (ts.isVariableDeclaration(n) && ts.isIdentifier(n.name)) slot(n, declared(n), 'local');
  else if (ts.isParameter(n) && ts.isIdentifier(n.name)) slot(n, declared(n), 'param');
  else if ((ts.isPropertySignature(n) || ts.isPropertyDeclaration(n))) slot(n, declared(n), 'field');
  else if (ts.isFunctionLike(n) && n.body) { const t = returns(n); if (t) slot(n, t, 'result'); }
  ts.forEachChild(n, visitDecl); }
function made(e, want) { e = ts.skipParentheses(e);
  if (ts.isStringLiteralLike(e)) return [{ok:1}];
  if (ts.isAsExpression(e) || ts.isTypeAssertionExpression?.(e) || ts.isSatisfiesExpression(e) || ts.isNonNullExpression(e)) {
    const s = set(ck.getTypeAtLocation(e.expression)); if (s || ts.isSatisfiesExpression(e) || ts.isNonNullExpression(e) || e.type?.getText() === 'const') return made(e.expression, want);
    return [{why: 'cast', n:e}]; }
  if (ts.isConditionalExpression(e)) return [...made(e.whenTrue, want), ...made(e.whenFalse, want)];
  if (ts.isBinaryExpression(e)) { const k = e.operatorToken.kind; if ([ts.SyntaxKind.BarBarToken, ts.SyntaxKind.QuestionQuestionToken, ts.SyntaxKind.AmpersandAmpersandToken].includes(k)) return [...made(e.left, want), ...made(e.right, want)];
    if (k === ts.SyntaxKind.EqualsToken || k === ts.SyntaxKind.CommaToken) return made(e.right, want); }
  if (ts.isAwaitExpression(e)) return made(e.expression, want);
  const t = ck.getTypeAtLocation(e); if (t.flags & (absent|F.Never)) return [{ok:1}];
  if (t.flags & F.Any) return [{why:'any', n:e}];
  if (ts.isIdentifier(e) || ts.isPropertyAccessExpression(e)) { let s = ck.getSymbolAtLocation(e); if (s && s.flags & ts.SymbolFlags.Alias) s = ck.getAliasedSymbol(s);
    if (s) { if (e.kind===ts.SyntaxKind.Identifier && s.name==='undefined') return [{ok:1}];
      const ds = s.declarations ?? []; const known = ds.filter(d => slots.has(d)); if (known.length && known.length === ds.length) return known.map(d => ({slot:d}));
      const dt = ck.getTypeOfSymbol(s); if (ds.some(d => !own(d.getSourceFile()))) return [{why:'library', n:e}];
      if (dt.flags & F.String) return [{why: set(t) ? 'narrowed' : 'string', n:e}];
      if (dt.flags & (F.TypeParameter|F.IndexedAccess|F.Conditional)) return [{why:'generic', n:e}];
      if (dt.flags & (F.Any|F.Unknown)) return [{why: set(t) ? 'narrowed' : 'any', n:e}];
      if (set(t) || set(dt) || mixed(dt)) return [{why: mixed(dt) ? 'mixed' : 'derived', n:e}]; } return [{why:'other', n:e}]; }
  if (ts.isElementAccessExpression(e)) return [{why: set(t) ? 'element' : 'other', n:e}];
  if (ts.isCallExpression(e)) { const d = ck.getResolvedSignature(e)?.declaration; if (d && slots.has(d)) return [{slot:d}];
    return [{why: d && !own(d.getSourceFile()) ? 'library' : 'call', n:e}]; }
  if (t.flags & F.String) return [{why:'string', n:e}];
  return [{why:'other', n:e}]; }
const def = (d, e) => { if (d && slots.has(d)) { if (!defs.has(d)) defs.set(d, []); defs.get(d).push(...made(e, slots.get(d).set)); } };
function visitDefs(n) {
  if ((ts.isVariableDeclaration(n) || ts.isParameter(n) || ts.isPropertyDeclaration(n)) && n.initializer) def(n, n.initializer);
  else if (ts.isVariableDeclaration(n) && ts.isForOfStatement(n.parent.parent) && slots.has(n)) { if (!defs.has(n)) defs.set(n, []); defs.get(n).push({why:'element', n}); }
  else if (ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.EqualsToken) { const s = ck.getSymbolAtLocation(n.left); for (const d of s?.declarations ?? []) def(d, n.right); }
  else if (ts.isReturnStatement(n) && n.expression) { let f = n.parent; while (f && !ts.isFunctionLike(f)) f = f.parent; def(f, n.expression); }
  else if (ts.isPropertyAssignment(n) || ts.isShorthandPropertyAssignment(n)) { const c = ts.isObjectLiteralExpression(n.parent) && ck.getContextualType(n.parent); const nm = n.name.getText().replace(/['"]/g,'');
    if (c) for (const t of (c.isUnion() ? c.types : [c])) { const s = t.getProperty?.(nm); for (const d of s?.declarations ?? []) if (slots.has(d)) {
      if (ts.isPropertyAssignment(n)) def(d, n.initializer); else { const v = ck.getShorthandAssignmentValueSymbol(n); const vd = v?.valueDeclaration; defs.set(d, [...(defs.get(d) ?? []), slots.has(vd) ? {slot:vd} : {why:'other', n}]); } } } }
  else if (ts.isCallExpression(n) || ts.isNewExpression(n)) { const d = ck.getResolvedSignature(n)?.declaration; if (d?.parameters) (n.arguments ?? []).forEach((a, i) => { const q = d.parameters[i]; if (q && !ts.isSpreadElement(a)) def(q, a); }); }
  if (ts.isArrowFunction(n) && !ts.isBlock(n.body)) def(n, n.body);
  ts.forEachChild(n, visitDefs); }
const srcs = p.getSourceFiles().filter(own); srcs.forEach(visitDecl); srcs.forEach(visitDefs);
function solve(allow) { const bad = new Map(); let again = true; while (again) { again = false; for (const [d, ms] of defs) if (!bad.has(d)) for (const m of ms) {
  if (m.why && !allow.includes(m.why)) { bad.set(d, m.why); again = true; break; } if (m.slot && bad.has(m.slot)) { bad.set(d, 'from:'+bad.get(m.slot).replace(/^from:/, '')); again = true; break; } } } return bad; }
const multi = [...slots].filter(([,s]) => s.set.size > 1), one = slots.size - multi.length;
const cnt = b => multi.filter(([d]) => b.has(d)).length;
const base = solve(['element']), why = {}; for (const [d] of multi) if (base.has(d)) why[base.get(d)] = (why[base.get(d)] ?? 0) + 1;
const exp = multi.filter(([,s]) => s.exported && s.what !== 'local');
console.log(JSON.stringify({name, files:srcs.length, slots:multi.length, oneText:one, mixed:mixedSlots.size, listsOf:elems.size, generic:generic.size, text:cnt(base), textIfNarrowedOk:cnt(solve(['element','narrowed'])), textIfCastOk:cnt(solve(['element','cast'])), textIfBothOk:cnt(solve(['element','narrowed','cast'])), why, exported:exp.length, exportedText:exp.filter(([d]) => base.has(d)).length}));
if (process.env.LIST) for (const [d, s] of multi) if (base.has(d)) { const m = defs.get(d).find(m => m.why); console.log(' ', at(d), s.what, s.exported?'exported':'', base.get(d), m ? m.n.getText().slice(0,60)+' @'+at(m.n) : ''); }
