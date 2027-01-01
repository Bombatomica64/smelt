// How objects are held in real sources. usage: own.cjs <typescript dir> <name> files...
// An object site is `new C()` of an own class or an object literal of an own, written-after-creation type (the ones Smelt puts behind Rc<RefCell>).
const [,, tsdir, name, ...rest] = process.argv; const ts = require(tsdir), path = require('path');
const files = rest.filter(f => !/\.(test|spec|bench|test-d)\.|\/(__tests__|tests?|benchmarks?|docs)\//.test(f.replace(/.*census\/apps/, '')));
const p = ts.createProgram(files, {strict:true, target:99, module:99, moduleResolution:100, skipLibCheck:true, noEmit:true, jsx:1, experimentalDecorators:true});
const ck = p.getTypeChecker(), K = ts.SyntaxKind, F = ts.TypeFlags;
const own = f => !f.isDeclarationFile && !/node_modules/.test(f.fileName), srcs = p.getSourceFiles().filter(own);
const T = n => { try { return ck.getTypeAtLocation(n); } catch { return null; } };
const arms = t => !t ? [] : t.isUnion() || t.isIntersection() ? t.types : [t];
const isObj = d => d && own(d.getSourceFile()) && (ts.isInterfaceDeclaration(d) || ts.isClassLike(d) || ts.isTypeLiteralNode(d) || ts.isObjectLiteralExpression(d));
const decl = t => { for (const u of arms(t)) { const d = u.symbol?.declarations?.find(isObj); if (d && u.flags & F.Object && !u.getCallSignatures().length) return d; } return null; };
const assign = k => k >= K.FirstAssignment && k <= K.LastAssignment;
const fnOf = n => { let x = n.parent; while (x && !ts.isFunctionLike(x)) x = x.parent; return x; };
const walk = (n, f) => { f(n); ts.forEachChild(n, c => walk(c, f)); };
// Types some property of which is written after the constructor.
const written = new Set();
const target = n => n && ts.isPropertyAccessExpression(n) ? n : null;
for (const s of srcs) walk(s, n => { let l = null;
  if (ts.isBinaryExpression(n) && assign(n.operatorToken.kind)) l = target(n.left);
  else if ((ts.isPrefixUnaryExpression(n) || ts.isPostfixUnaryExpression(n)) && (n.operator === K.PlusPlusToken || n.operator === K.MinusMinusToken)) l = target(n.operand);
  if (!l) return; if (l.expression.kind === K.ThisKeyword && ts.isConstructorDeclaration(fnOf(n) ?? n)) return;
  const d = decl(T(l.expression)); if (d) written.add(d); });
// What a name is used for. looks: read through; else the first reason it gets away.
const uses = new Map(); for (const s of srcs) walk(s, n => { if (ts.isIdentifier(n)) { let y = ck.getSymbolAtLocation(n); if (y && ts.isShorthandPropertyAssignment(n.parent)) y = ck.getShorthandAssignmentValueSymbol(n.parent); const d = y?.valueDeclaration; if (d && d.name !== n && (ts.isVariableDeclaration(d) || ts.isParameter(d))) { if (!uses.has(d)) uses.set(d, []); uses.get(d).push(n); } } });
const LOOK = /^(push|pop|shift|unshift|forEach|map|filter|find|findIndex|some|every|reduce|join|includes|indexOf|slice|sort|get|set|has|delete|add|keys|values|entries|splice|flatMap|concat|at|length|size)$/;
const memo = new Map();
function use(e, d, deep = 0) { // e: an expression that is the object; answers look, or how it gets away
  let u = e.parent; while (ts.isParenthesizedExpression(u) || ts.isNonNullExpression(u) || ts.isAsExpression(u)) { e = u; u = u.parent; }
  if (ts.isPropertyAccessExpression(u) && u.expression === e) { const c = u.parent; if (!(ts.isCallExpression(c) && c.expression === u)) return 'look';
    const m = ck.getResolvedSignature(c)?.declaration; if (!m || !own(m.getSourceFile())) return LOOK.test(u.name.text) ? 'look' : 'library'; return thisStays(m, deep) ? 'look' : 'method keeps this'; }
  if (ts.isElementAccessExpression(u) && u.expression === e) return 'look';
  if (ts.isForOfStatement(u) && u.expression === e || ts.isSpreadElement(u) || ts.isSpreadAssignment(u)) return 'look';
  if (ts.isBinaryExpression(u)) { const k = u.operatorToken.kind; if (k === K.EqualsToken && u.right === e) return ts.isPropertyAccessExpression(u.left) || ts.isElementAccessExpression(u.left) ? 'stored' : 'other name'; if (k === K.EqualsToken) return 'look'; if ([K.BarBarToken, K.QuestionQuestionToken, K.AmpersandAmpersandToken].includes(k)) return use(u, d, deep); return 'look'; }
  if (ts.isIfStatement(u) || ts.isPrefixUnaryExpression(u) || ts.isTypeOfExpression(u) || ts.isExpressionStatement(u) || ts.isTemplateSpan(u) || ts.isWhileStatement(u)) return 'look';
  if (ts.isConditionalExpression(u)) return u.condition === e ? 'look' : use(u, d, deep);
  if (ts.isReturnStatement(u) || ts.isArrowFunction(u)) return 'returned';
  if (ts.isVariableDeclaration(u) && u.initializer === e) return ts.isIdentifier(u.name) ? (stays(u, deep + 1) ? 'look' : 'other name') : 'look';
  if (ts.isCallExpression(u) || ts.isNewExpression(u)) { const i = (u.arguments ?? []).indexOf(e); const g = ck.getResolvedSignature(u)?.declaration; if (i < 0) return 'look';
    if (!g || !own(g.getSourceFile())) { const x = ts.isPropertyAccessExpression(u.expression) ? u.expression.name.text : ''; return /^(push|unshift|set|add|splice|fill)$/.test(x) ? 'stored' : /^(log|error|warn|stringify|keys|values|entries|max|min|includes|indexOf|has|get)$/.test(x) ? 'look' : 'library'; }
    const q = g.parameters?.[Math.min(i, g.parameters.length - 1)]; if (!q || q.dotDotDotToken) return 'library'; return stays(q, deep + 1) ? 'look' : 'argument kept'; }
  if (ts.isPropertyAssignment(u) || ts.isShorthandPropertyAssignment(u) || ts.isArrayLiteralExpression(u) || ts.isPropertyDeclaration(u)) return 'stored';
  if (ts.isAwaitExpression(u) || ts.isYieldExpression(u)) return 'library'; return 'other'; }
function stays(d, deep = 0) { if (!ts.isIdentifier(d.name)) return true; if (memo.has(d)) return memo.get(d); if (deep > 6) return false; memo.set(d, true); const f = fnOf(d);
  const r = (uses.get(d) ?? []).every(n => use(n, d, deep) === 'look' && (fnOf(n) === f || inCallback(fnOf(n), f))); memo.set(d, r); return r; }
// A callback given straight to an array or map method runs inside the frame.
function inCallback(g, f) { while (g && g !== f) { const u = g.parent; if (!(ts.isCallExpression(u) && ts.isPropertyAccessExpression(u.expression) && LOOK.test(u.expression.name.text))) return false; g = fnOf(g); } return true; }
const thisMemo = new Map();
function thisStays(m, deep) { if (!m.body) return false; if (thisMemo.has(m)) return thisMemo.get(m); if (deep > 6) return false; thisMemo.set(m, true); let ok = true;
  walk(m.body, n => { if (n.kind === K.ThisKeyword && ok && use(n, null, deep + 1) !== 'look') ok = false; }); thisMemo.set(m, ok); return ok; }
const c = { lines: 0, objects: 0, a_frame: 0, returned: 0, b_stored_once: 0, b_stored_then_used: 0, twice: 0, away: 0, plainObjects: 0, callbacks: 0, callbacks_direct: 0, lists: 0, lists_frame: 0, names: 0, names_borrow: 0, cursors: 0, cursors_look: 0, switch_text: 0 };
const why = {};
for (const s of srcs) { c.lines += s.getLineAndCharacterOfPosition(s.end).line;
  walk(s, n => {
    const made = ts.isNewExpression(n) || ts.isObjectLiteralExpression(n), list = ts.isArrayLiteralExpression(n) && !ts.isBinaryExpression(n.parent);
    if (made || list) { const t = made ? T(n) : null, d = made ? decl(ts.isObjectLiteralExpression(n) ? ck.getContextualType(n) ?? t : t) : null; let yes = list;
      if (made && d) { if (written.has(d)) { c.objects++; yes = true; } else c.plainObjects++; } if (list) c.lists++;
      if (yes) { const u = n.parent; let r;
        if (ts.isVariableDeclaration(u) && ts.isIdentifier(u.name)) { const f = fnOf(u), all = (uses.get(u) ?? []).map(x => fnOf(x) === f || inCallback(fnOf(x), f) ? use(x, u) : 'captured'); const out = all.filter(x => x !== 'look');
          const last = all.length ? all[all.length - 1] : 'look'; if (!f) r = 'module'; else r = !out.length ? 'frame' : out.every(x => x === 'returned') ? 'returned' : out.length === 1 && out[0] === 'stored' ? (last === 'stored' ? 'stored once' : 'stored then used') : out.filter(x => x === 'stored').length > 1 || (out.includes('stored') && out.includes('returned')) ? 'twice' : out.find(x => x !== 'stored' && x !== 'returned'); }
        else { const x = use(n, null); r = x === 'look' ? 'frame' : x === 'stored' ? 'stored once' : x; }
        if (list) { if (r === 'frame') c.lists_frame++; } else { if (r === 'frame') c.a_frame++; else if (r === 'returned') c.returned++; else if (r === 'stored once') c.b_stored_once++; else if (r === 'stored then used') c.b_stored_then_used++; else if (r === 'twice') c.twice++; else { c.away++; why[r] = (why[r] ?? 0) + 1; } } } }
    if (ts.isArrowFunction(n) || ts.isFunctionExpression(n)) { c.callbacks++; if (inCallback(n, fnOf(n)) && ts.isCallExpression(n.parent)) c.callbacks_direct++; }
    // A local that names an object held elsewhere: read from a field, an element or a map.
    if (ts.isVariableDeclaration(n) && ts.isIdentifier(n.name) && n.initializer && fnOf(n)) { let i = n.initializer; while (ts.isNonNullExpression(i) || ts.isParenthesizedExpression(i) || ts.isAsExpression(i)) i = i.expression;
      const read = ts.isPropertyAccessExpression(i) || ts.isElementAccessExpression(i) || ts.isCallExpression(i) && ts.isPropertyAccessExpression(i.expression) && /^(get|find|at)$/.test(i.expression.name.text); const d = decl(T(n)); if (read && d && written.has(d)) { c.names++; if (stays(n)) c.names_borrow++; } }
    if (ts.isVariableDeclaration(n) && ts.isIdentifier(n.name) && ts.isForOfStatement(n.parent.parent)) { const d = decl(T(n)); if (d && written.has(d)) { c.names++; if (stays(n)) c.names_borrow++; } }
    if (ts.isBinaryExpression(n) && n.operatorToken.kind === K.EqualsToken && ts.isIdentifier(n.left)) { let r = n.right; while (ts.isNonNullExpression(r)) r = r.expression; if (ts.isPropertyAccessExpression(r) && ts.isIdentifier(r.expression) && r.expression.text === n.left.text && decl(T(r))) { c.cursors++; const d = ck.getSymbolAtLocation(n.left)?.valueDeclaration; if (d && uses.get(d)?.every(x => x === n.left || use(x, d) === 'look')) c.cursors_look++; } }
    if (ts.isSwitchStatement(n) && ts.isPropertyAccessExpression(n.expression) && arms(T(n.expression)).length > 1 && arms(T(n.expression)).every(x => x.flags & F.StringLiteral)) c.switch_text++;
  }); }
console.log(JSON.stringify({ name, ...c, why }));
