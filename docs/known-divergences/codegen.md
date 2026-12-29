# Known divergences from the reference deobfuscator: Codegen

Untwist prints through `oxc_codegen`, the reference deobfuscator through Babel's generator. The two spell some shapes
differently, and `CodegenOptions` (`oxc_codegen-0.148.0/src/options.rs`) exposes none of them.
Untwist makes a default-on change to the printed text only where every byte differential stays
identical and the shape is measured byte-for-byte against the reference deobfuscator's own CLI output on a synthetic
fixture that then joins the differential.

- **Pretty output matches Babel's array and `function` spelling, not oxc's defaults.** `oxc_codegen`
  breaks an array literal of more than two elements onto one line per element and prints `function(`
  for an anonymous function, `async function(` for an anonymous async one; Babel, which is the reference deobfuscator's
  printer, never breaks an array literal — the longest line in `fixtures/real-world/game.js.snap` is
  170,982 characters — and always prints `function (`. Neither is configurable in `CodegenOptions`,
  so `untwist_core::reflow` re-parses the printed text and edits it by node span **and by the bytes
  at that span** — a method's span starts at its `(`, so an offset alone could land inside a string —
  never by string search, so no byte inside a literal is touched. It runs to a fixpoint so a nested
  literal collapses outer-last. An array with a multi-line element, or a comment between elements,
  keeps its breaks, which is what confines the change to shapes the fixtures lack. `PrintStyle::Compact`
  is untouched, so every `xtask diff-*` harness compares exactly what it compared before.
  `fixtures/unminify/codegen-arrays.js` and `codegen-function-spacing.js` are byte-identical to
  the reference deobfuscator's own output without normalisation. The cost — one re-parse of the printed program per
  fixpoint pass — is small next to the passes themselves.
- **A collapse only crosses gaps that are pure separators.** The text between `[` and the first
  element, between two elements, and between the last element and `]` must be whitespace plus exactly
  the one comma a separator carries (none at the two ends). The printed program is parsed with
  `preserve_parens: false`, so a parenthesised element's span excludes its parentheses — in
  `[(x, y), c, d]` the sequence's span is `x, y` and the "gaps" hold `(` and `)` — and a collapse that
  assumed a gap were only whitespace and a comma would print `[x, y, c, d]`, a four-element array.
  Such an array keeps oxc's one-element-per-line form; Babel prints `[(x, y), c, d]`.
- **An array holding a hole keeps its breaks.** An `Elision`'s span is its own comma, so the gaps
  around it are not separators. Babel spells `[1, , 3, , 5]` as `[1,, 3,, 5]` and `[1, 2, 3, ,]` as
  `[1, 2, 3,,]`; Untwist prints each element on its own line, as oxc does
  (`var a = [\n  1,\n  ,\n  3,\n  ,\n  5\n];`, pinned by `a_sparse_array_keeps_its_lines`). Recorded
  residue.
- **Every comment inside an array literal is dropped.** oxc 0.148's Pretty printer runs with
  `CommentOptions::default()` and prints no comment between `[` and `]`, so `[1, /* two */ 2]`
  comes out as `[1, 2]` where Babel keeps the comment. This is itself a Babel divergence, and it is
  why `holds_a_comment` in `crates/untwist-core/src/reflow.rs` — the guard that refuses to collapse a
  gap holding a comment — is unreachable in practice; it is kept against a later oxc release
  that preserves comments. Recorded residue.
- **An array with a multi-line element keeps every element on its own line.** Babel joins the
  brackets and the one-line elements and lets the last element run on — `[1, 2, function () {\n  x();\n}]`
  — where Untwist prints `[\n  1,\n  2,\n  function () {\n    x();\n  }\n]`. Collapsing it would
  also have to re-indent the element's body, which is the part the reflow deliberately does not do.
  Recorded residue.
- **Numeric literals print in oxc's shortest spelling, not the source's.** `oxc_codegen` never prints
  a `NumericLiteral`'s raw text (`gen.rs:1437-1474`, `print_non_negative_float`), in Pretty as in
  Compact: `0.00002` prints as `2e-5`, `0.000503905` as `503905e-9`, `0.00201562` as `.00201562`.
  Babel prints the raw text. A Compact-normalised differential cannot see this, because both sides
  are re-printed by oxc. Not a reflow concern; recorded as the codegen residue the measurement found.
- **A single-property object literal stays on one line.** oxc prints `{ m: function () {\n  return 6;\n} }`
  where Babel breaks every object with a property: `{\n  m: function () {\n    return 6;\n  }\n}`.
  Two or more properties break on both sides. Not a reflow concern; recorded residue.
- **A surviving self-defending check's read target is printed on one line.** obfuscator.io's `selfDefending` emits three checks that read a function's
  own source. Pretty printing that function across lines makes each check fail, so the printed
  program hangs or throws where the input ran. During the first reflow pass, a variable declarator
  (`var`, `let` or `const`) whose initialiser is one of these templates, or an expression statement
  `<name> = <template>` (a plain `=` to a bare name; not `+=`, `??=`, `||=` or `&&=`, a
  destructuring or member target, a chained `a = b = <template>`, a class field, or an assignment
  inside a larger expression), has the function its check reads printed on one line:
  - **G1, the single-call controller** (`var f = <true>; return function (c, fn) { var r = f ?
    function () { … if (fn) { var x = fn[<any key>](c, arguments); fn = null; return x; } } :
    function () {}; f = <false>; return r; }`, with the sequence forms `return f = …, r` and
    `return fn = null, x`). Its target is `r`. Its reader searches `(((.+)+)+)+$`, which matches any
    text without a line terminator and backtracks exponentially on one that has a break.
  - **G2, the `newState` constructor** (`this.<k> = p; this.<k> = [1, 0, 0]; this.<k> = function ()
    { return "newState"; }; this.<k> = "\w+ *\(\) *{\w+ *"; this.<k> = "['|\"].+['|\"];? *}"`, as
    five statements or one sequence). Its target is the `newState` function. The regex built from
    the two strings matches `function () {return "newState";}` exactly as it matches the obfuscator's
    `function(){return'newState';}`.
  - **G3, the self-reading base64 helper** (an optional leading 65-character alphabet, which
    terser inlines into the `indexOf` call, then `var a = "", b = "", c = a + <id>` as one or
    three declarations, and a `for` holding `c.charCodeAt(<e> + 10) - 10 !== 0`, or terser's
    `!=`). Its target is the helper itself. That test asks only whether the character at each
    offset is a line feed, so it is constant-true on any single-line text.

  Every template is also matched at its own function wherever that function stands (a `return`
  argument, a call argument, a branch, uglify's `x.k = e = function (i) { … }` inside a sequence),
  not only in the declarator and assignment slots above. Before this (R51-SD) a G2 or G3 template
  that uglify or terser had folded into a sequence was left across lines, and 90 of the 240
  default, `--unsafe` and reprint runs of the obfuscator-versions matrix's selfDefending cells
  printed something else or hung. For G1, obfuscator.io's dead-code injection wraps the
  controller in `if (<opaque test>) { … } else { <junk> }` (terser: `if (!t) { … } { <junk> }`),
  around the `var f = true; return function (c, fn) { … }` pair and around the choice inside the
  two-parameter function, and sometimes puts a decoy copy of the template (with foreign names)
  in the other branch; control-flow flattening, string-array wrappers and transformObjectKeys put
  proxy tables (`var t = { k: function (a, b) { var w = d; return a === b; } }`), aliases and
  split tables (`var h = {}; h[k] = v;`) in front of the choice and of the forwarding call. So
  the two-parameter function may hold any statements before the choice, the choice may sit up
  to four `if` branches deep in either branch (every branch is tried, and
  the decoy does not match), and the target `r` only has to hold the forwarding call
  `fn[<any key>](c, arguments)` and the reset `fn = null` somewhere outside its nested
  functions. The flag, the empty alternate `function () {}` and the closing `f = false; return
  r` (or `return f = false, r`, hoisted function declarations skipped, unreachable code after it
  allowed) stay exact. A minifier folds the choice into the return,
  `return r = f ? function () {…} : function () {}, f = !1, r` (uglify-js on versions 0.x to 2.x),
  also as one arm of a conditional or in an `if` without a block, and Untwist's own output splits
  that again into `r = f ? … : …; f = false; return r`. All of these are matched: `r` may be declared
  in the function, be its third parameter or belong to an outer scope, `f` may be reset to any
  constant that counts as false, and `fn` to `null` or `undefined`. A function of this shape that is not a guard is
  printed on one line too; that costs readability, never behaviour, since a one-line print is
  used only when it re-parses to the same tree (`reflow_guard_shapes.rs`,
  `fixtures/self-defending`).

  The templates also accept leading constant tables (`var k = { a: "0x37a" }`) before the controller
  and inside `r`, and numbers written as literal arithmetic (`-1385 * -1 + -7397 + 6013`), which is
  how obfuscator.io's numbers-to-expressions prints them. Every other anchor stays exact, and a
  near-miss keeps today's text.

  The one-line text is the function printed Pretty with no comments, indent 0 and its line breaks
  removed, then reflowed to a fixed point, so a later pass never changes it. It is used only if
  re-parsing it gives oxc's minified print of the original function (AST equality), or of that
  function's print across lines parsed again (an infinite number is printed as the name `Infinity`,
  `guard_numbers.rs`). Otherwise, as for
  a target holding a raw line break in a template literal, the function keeps today's lines and the
  note "a self-defending check that reads a function's own source survived, but that function holds
  a line break no one-line print can remove" is emitted. Applies in every Pretty mode, the conservative comparison mode
  included; the Compact differentials are untouched.

  Each guard is noted once per input. A bundle module is printed again from its tree, so its reflow
  meets a guard the input's reflow already printed on one line (or kept) across lines again; the
  module's text is rewritten the same way, but the guard is not counted a second time (5b row 26).
  The count keys a guard on its one-line text with the names it binds or reads replaced by their
  order of first use, so a guard whose names unpack renames (for example a check that reads a
  renamed module parameter) is not counted again (`bundle.rs`,
  `a_guard_whose_text_unpack_renames_is_noted_once`). Numbers, strings, regular expressions (by
  the previous-token rule), property names after `.` and object or method keys are kept as written,
  and a template's substitutions are read as code, so two guards that differ in any of those are
  counted apart (`reflow_guards.rs`). A guard that unpack changes in any other way, or whose
  regular expression spells a renamed name, is counted again.

  For comparison, Babel's printer breaks the same guards in the reference deobfuscator's `deobfuscate: false` output.
  When a unit decodes, protections removes the guards as the reference deobfuscator does, so nothing is left to print.

  **Premise.** A surviving template is printed as the obfuscator emits it, on one line. For an
  input whose guard already fires when Untwist reads it, Untwist's output runs where the input hangs
  or throws. That input is either multi-line text (beautified obfuscator.io output), or, for G2 only,
  any single-line spelling of the `newState` function that its regex rejects, such as a space after
  `{` (`function(){ return 'newState'; }`): the compact print passes the check where the input
  failed it. G1 and G3 do not depend on spacing, and the direction is always fail to pass
  (`guard_behaviour.rs`, `a_single_line_state_function_its_regex_rejects_is_the_documented_premise`).
  Proving the input text single-line would need a walk on every row and the arena kept alive across
  the reflow; obfuscator.io never emits the template multi-line or spaced. A span-based check that
  rides an existing walk could lift this premise.
- **The string decoder's line-break test is printed on one line if the input held it on one line.**
  obfuscator.io's decoder runs `if (("" + function () { return 0; }).indexOf("\n") === -1) { new X(D).m(); }`,
  and in a layered program `X` can hold a layer's console disable. Printed across lines, the test skips the
  check. It is joined only in this shape: no `else`, nothing else in the block, `X` ends with its five
  state assignments, `m` counts the regex test down, and `D` is stored in `X` and otherwise only called.
  The checker's word function (`function () { return "newState"; }`, whose text the regex reads) then
  keeps the input's one line too. The two halves of the regex, when they are constants, must be
  obfuscator.io's; they and the word may still be encoded, as `+` and calls to plain names with
  constant arguments. Every other line-break test is printed
  across lines and answers "several lines", also where the input held it on one line. Since the check now
  runs as in the input, an output can hang, throw or stay silent where the input does, although it ended
  quietly in 0.9.0 (`reflow_line_break_tests.rs`, `printed_line_tests.rs`).
- **Known gap: a state check with an encoded regex of its own.** A regex that is still encoded cannot be
  compared, and the check is joined as if it were obfuscator.io's. Hand-written code such as
  `this.d = k(0); this.e = k(1);`, where `k` returns the halves of `/function\(\)\{return'newState';\}/`,
  passes its check in the input and fails it in the output, which prints the word function as
  `function () {return "newState";}`. No obfuscator.io output has another regex, and leaving encoded
  checks alone breaks real layered files.
- **Known gap: an input that fails its own state check may finish in the output, in both lanes.** Where a
  second layer rewrote the word function (`function(){return t['c' + 'W'];}`), the regex fails and the
  input fills the heap until node stops it or it throws `RangeError: Invalid array length`. The output
  resolves the word and prints it as the regex expects, or loses the check with the decoder, so the
  program ends normally (`printed_line_tests.rs`, `rnd003-n3--functions` of
  `tools/obfuscated/sweep.mjs`). 0.9.0 does the same.
- **Known gap: a state check whose word function holds an infinite number is skipped, in both lanes.**
  With `function () {return k("0x2", 1e999);}` as the word function the number is printed as `Infinity`,
  and the line-break test is not recognised in the printed text. The test and the word function are both
  printed across lines, so the test answers "several lines" and the check does not run. An input that
  fails the check throws `RangeError: Invalid array length`, and its output ends normally. The two
  functions always stay together, so an output cannot fail a check its input passes
  (`placed_line_tests.rs`). 0.10.1 does the same.
- **An infinite number as a plain object key is printed as the name `Infinity`.** oxc prints `{ 1e999: v }` as the
  computed key `{ [Infinity]: v }`. That reads a variable called `Infinity` if there is one, and V8 lists a repeated
  computed key at another place than a repeated plain one when a spread sits between the two. The name
  `{ Infinity: v }` is the same key and reads nothing. A negative infinite key, which only a pass can make, is
  printed as `"-Infinity"` (`eval_numbers.rs`).
- **A G1 check whose read target would still print across lines passes the input through.**
  The G1 templates above are a recogniser, so a near-miss used to leave the target across lines
  and the output hung (javascript-obfuscator 5.10.1 with dead-code injection, R51-SD). Every input
  is now also checked for the G1 reader: a `var n = c(this, <parameterless function or arrow>)`
  (block or expression body, extra arguments after the callback allowed; the first argument
  may be any expression or a spread, since self-defending removal keeps such calls),
  `n = c(this, …)` or the control-flow proxy form `n = t.k(c, this, …)`, whose callback holds a
  chain of at least three calls that passes `n` back in
  (`n.toString().search(r).toString().constructor(n)…`, or the older
  `Q.constructor("return /" + this + "/")().constructor(r).test(n)`; string-array calls in the
  keys do not matter), or calls a method of a new object with `n` as its only argument
  (`new RegExp(r).test(n)`, the no-eval form of versions 0.x to 2.x, whatever the keys). The check runs on the final printed text, not on what the reflow meant to
  print: when the final tree holds a reader, the output is parsed again with scope analysis. `c`
  is resolved by binding, not by name. It must be a `var`/`let`/`const` binding (no parameter,
  function, class, catch or import binding of it, no destructuring) that gets its values from
  initialisers and plain `c = …` assignments only. Each value must be a controller that passes, or
  plain data (a literal, or an object or array that holds only literals all the way down: minifiers
  reuse a variable), and at least one a controller; a program with a `with`
  statement has no resolved controller, and neither does a `var`/`let` controller when a direct
  `eval` inside its scope takes an argument that is not a string literal without escapes, or
  whose text spells the controller's name (a `const` cannot be rewritten that way). A write through the global
  object (`window.c = …`, an indirect `eval`) is not seen. When `c` is not a name, the callee itself is
  the controller. Every two-parameter controller target inside that value, in every branch the
  template matches and at any depth, must be printed without a line break in the output. So must
  every other `f ? function () { … } : function () {}` in that value, and every function in the
  handed-out function that calls its second parameter with `apply` and then sets it to `null` or `undefined`,
  whatever picks it (`if`/`else`, a returned `?:`, a flattened `switch`). A choice that is found and
  joined does not vouch for one that is not. That includes the controller's own choice when
  control-flow flattening has moved it into a `switch`: it is not joined, so such a file is passed
  through when the choice prints across lines, even if joined choices of nested controllers stand
  beside it. A choice whose undeclared `f` can never be on does not count (dead-code injection leaves
  such copies). That holds for an `f` the script neither binds nor writes, and for one that is only
  ever set to a constant that counts as false, when the handed-out function names `fn` only inside a
  joined target and does not reach its arguments another way, or when the copy stands outside every
  handed-out function the check recognises. It does not hold when the script could switch `f` on out
  of sight: `f` is a name the language or a host defines (`escape`, `name`, `status`, `Math`), as far
  as untwist's lists of such names go: they are finite, and a host can define a name that is not on
  them; it is spelled as a property, or as a word in a string or template that untwist can read, joined pieces
  and constant variables included; the script spells `eval` as a name, a property or a
  word in such a string, or holds a `with` (an `eval` reached under a key put together at run time,
  `globalThis[["ev", "al"].join("")]`, is not seen); it
  writes an unknown key on the global object (`globalThis[k()] = …`); or another script given in the
  same run writes `f`. A copy that forwards the real `c` and `fn` counts whatever its
  flag. A copy that tests the controller's own `f` does not count when it stands in the function the
  controller itself returns, and that function names `fn` only inside the joined target and does not
  reach its arguments another way: the callback that reads the text runs only through `fn`, so no
  call that hands out the copy ever reads it. In a function the controller only calls or returns by
  name the copy counts, because a wrapper around it can keep the callback
  (`return function (a, b) { saved = b; return h(a, b); }`). "Another
  way" is `arguments` itself, or the name `arguments` or `caller` spelled anywhere as a property or
  in readable text (`h.arguments[1]`, `leak.caller`), in this script or another one of the same run.
  No copy is discounted for a reader whose own `n` is undeclared or gets a value more than once in
  the script (a second `var n = …`, a later assignment, a parameter): another reader's callback
  could then run and read this one's copy.
  A reset to `undefined` counts only while the script neither binds nor assigns that name and
  holds no direct `eval` or `with`. Other functions in the controller, such as the copies of other
  protections that dead-code injection leaves there, may print across lines. The printer joins only
  the first choice it finds, so a controller that holds a second copy, even one that never runs, is
  passed through. Known gaps, where the output hangs and the input runs (hand-written; no generated
  file is known to have one):
  - A copy that is taken for dead but runs, because `f` is switched on where this run does not show
    it. The copy then calls `fn` by its own name from a function the check does not recognise as
    handed out (four parameters, another statement between the choice and the reset, a function
    called in place), or through another name inside the handed-out one. `f` is switched on by a
    script that was not given in the same run; or, in this script or another one of the run, by text
    put together at run time (`new Function(k())`, also through another name of `Function` or
    `.constructor`), or by an unknown key written through another name of the global object or a
    definer (`var g = globalThis; g[k()] = true`, `Object.assign(globalThis, k())`).
  - A copy behind the controller's own `f` in a function whose callback is read through a key
    untwist cannot work out or, with `--no-deobfuscate --no-unminify`, has not folded
    (`h[k()][1]` or `h[["argu", "ments"].join("")][1]` for `h.arguments[1]`), in this script or
    another one of the run, or by a script that was not given in the same run
    (`leak.caller.arguments[1]`).
  - One reader that runs more than once while `c` gets another controller in between: a wrapper in the
    first controller keeps the callback in a variable, and a copy in the second one calls it. The
    same with two readers when another script assigns this reader's `n`.
  - A controller variable replaced through the global object in a classic script (`globalThis.c = …`,
    `this.c = …`, `Object.assign(globalThis, { c: … })`, `Reflect.set`, a computed key): the
    controller the script assigns by name is checked, the one that runs is not. The same holds when
    another script of the page assigns `c`. In a module the two are different variables.
  - A reader whose callback is not written directly as the argument
    (`n = c(this, s = function () { … })`): it is not seen as a reader.
  - A controller in one script whose reader is in another, given together or apart. Each script is
    judged alone: the reader's script is passed through, but the controller's script holds no reader,
    so it is reformatted.
  - A hand-written controller that has a joined choice and also hands out a function with another
    body, printed across lines. Only `callee.apply(caller, arguments)` followed by `callee = null` is
    recognised. Not recognised are `callee.call(caller, ...arguments)`, `callee.call(caller)`, a rest
    parameter passed on, `callee.apply(caller, [].slice.call(arguments))`,
    `Reflect.apply(callee, caller, arguments)`, `callee.bind(caller).apply(null, arguments)`,
    `callee?.apply(caller, arguments)`, `callee.apply(this, arguments)`, a call through a copy
    (`var k = callee; callee = null; return k.apply(caller, arguments)`), a reset written as
    `false`, and a call inside an arrow in the function.
  - An `f` that gets its value where this script does not show it, together with such a body or with
    a choice in another two-parameter function inside the handed-out one: through the global object
    (`window["f"] = …`, `Object.defineProperty`), from an indirect `eval` or `new Function`, or in
    another script of the page (`let`, `const`, `class`, `var`, `function` or a plain assignment). An
    identifier is judged within one script.

  If the binding does not qualify, no target is found, or one is printed across lines, the input is passed through
  unchanged with the note "a self-defending check reads the source text of a function the output
  prints across lines (or one it cannot find), so the reformatted output would hang where the
  input runs; it is passed through unchanged". The tree walk that finds readers is unchanged; the
  second parse runs only for programs that hold one. A controller written as an arrow (terser's
  `unsafe_arrows`) is not a template, so those programs are passed through.
  Older obfuscator.io lines (0.x) also test, inside the same `c(this, cb)` callback, that a bait
  `function () { return "\x77\x69…"; }` keeps its hex escapes; no reprint keeps a string's
  escapes, so a callback holding a parameterless function returning `"window"` (assigned or called
  in place, as terser leaves it) passes the input through. The bait functions themselves
  (a parameterless function whose whole body is `return "dev"`, `"window"` or `"newState"`, the
  words obfuscator.io's checks read) are printed on one line wherever they stand.
  A function or class whose own text reaches a pattern test inside its body (nested functions
  included) is a reader of its own text too, as js-confuser's self-defending lock does with
  `new RegExp("\n")`: the name it is bound to (a declaration, a named function expression, a
  `var`, `let` or `const` declarator, a destructuring pattern or an assignment whose value holds
  the function), an alias of that name (`var h = f`, `h = "" + f`), or `String(f)`, `f.toString()`,
  `f + ""` or a template of it, passed to a `test` or `exec` call, to `call` or `apply` of such a
  method (`re.test.call(re, f)`, also through a variable that holds `re.test`), or to a call whose
  key is not a literal on a pattern (a regular expression literal, `RegExp(...)`, a `new` whose
  constructor is `RegExp` or the result of a call, or a binding that holds one: `re[k](f)`,
  `re[dec(1)](f)`, as js-confuser writes the lock once `duplicateLiteralsRemoval`,
  `stringConcealing` or a preset hides the `test` key and the `RegExp` name), or used as the
  receiver of a string method such as `search`, `match` or `indexOf`. Optional calls count the
  same. The argument must resolve to that binding: a nested
  parameter or variable of the same name is not the function. When the output prints such a
  function across lines, the input is passed through unchanged with the same note. The js-confuser pass removes such a
  lock only when the built-in scan is clean; a lock it keeps would otherwise hang after a pretty
  print (`fixtures/js-confuser/lock-self-defending--classes-1.js` in the default lane, found by
  the v0.7.0 fuzz differential).
  A function that adds its own name to a string (`c = a + F` inside `F`, declared or assigned,
  the G3 self-read) is a reader too: it must come out on one line the same way. Its
  `("" + function () { … }).indexOf("\n")` escape hatch only counts when the escape function is
  printed with a line break in the output; an escape printed on one line (an empty function, an
  expression arrow, a bait) leaves the self-read live. Every unpacked module is checked the same
  way on its own printed text; a module that fails makes the inputs be written without a bundle.
  When a stage panics, the tree printed instead is checked too. A source check of another shape
  (another obfuscator's, or a read through a member such as `F.toString()` outside G1) is not
  seen; see the premise on function source text below.
- **Function source text is not kept (the printer premise).** Untwist's output is a new spelling
  of the program in every mode, `--no-deobfuscate --no-unminify` included, so
  `Function.prototype.toString`, `String(f)`, `"" + f` and template substitutions of a function
  see the printed text, not the input's. A program whose behaviour depends on that text (a hash
  or length of a function, a comparison, a regular expression run over it) can behave
  differently after any print. The safe lane's behaviour-equality promise holds modulo function
  source text. The exceptions are the self-reading checks obfuscator.io emits: the G1-G3 read
  targets and the cookie check are printed on one line as the obfuscator emitted them, and a G1
  reader whose target cannot be printed that way passes the input through (item above). A check
  that compares a hash of a named function's text with a number or string stored in the program
  (js-confuser's `lock.integrity` and checks that work the same way) is an exception too: where
  the check is kept and the printed text differs from the checked one, the input is passed
  through (`INTEGRITY_TEXT_CHANGED`). Such a check is found by its data flow: the text of a
  function bound to a name reaches a function that reads code units (`charCodeAt`,
  `codePointAt`), and the result reaches an equality or `switch` with a literal. js-confuser's
  own check is also found when the text read is hidden (`stringSplitting`, `stringConcealing`, the
  presets): its guard keeps the hash in a property of the function it guards and compares it with a
  number, and that number is the hash of the function's text in the input. In a check of another
  make, a hidden read (`f["toStr" + "ing"]()`, `f[name(4)]()`) is found once Untwist has decoded the
  name, where a function that reads code units is given the function through a parameter. Checks of
  another make are not seen, so the output may fail them, when:
  - the read of the code units is hidden (`s["charCode" + "At"](i)`, `s.char\u0043odeAt(i)`, a name
    in a variable), the function's text is read through a hidden name without a parameter
    (`digest(add["toStr" + "ing"]())`), or a hidden name is not decoded;
  - the text is read another way, for example `f?.toString()`, an alias of `String` or of a saved
    `toString`, `globalThis.String(f)`, `(0, String)(f)`, `f.toLocaleString()`,
    `Function.prototype.toString.bind(f)()`, `Reflect.apply(Function.prototype.toString, f, [])`,
    `"".concat(f)`, `[f].join("")`, `t += f` or `var [t] = [f.toString()]`;
  - the function is a class, or is reached through an alias, `this`, `arguments`, a destructured
    parameter, a choice, a returned value, an object or an array;
  - the hash is computed in a function without a name or in a callback (`[...text].reduce(…)`),
    called through a member or an object, or the hash or the text is returned by another function;
  - the hash is passed to the function that compares it, is compared with a value that is not a
    literal chain (held in an object or array, `parseInt("…")`), or without `==`, `===` or
    `switch` (`h - N`, `h ^ N`, `[N].includes(h)`, `Object.is`);
  - the check (js-confuser's own too) is split over two input scripts or sits in an unpacked module,
    or it passes its values on through more than 16 assignments written in reverse order.

  The protections stage removes these checks where it proves the callback is obfuscator.io's own; the
  one-line print and the pass-through are for the lanes and programs where it does not.
- **A file is read as a script unless only the module goal makes sense of it, as node 22 reads a `.js` file.**
  Untwist parses the input as a classic script first, so `<!--` and `-->` stay comments (Annex B.1.1). It takes the
  module goal when the input is named `.mjs` (parsed as a module from the start), when the script parse fails and
  the module parse succeeds (`import`, `export`, `import.meta`, `await x`), or when the script declares one of the
  names of node's CommonJS wrapper (`require`, `exports`, `module`, `__filename`, `__dirname`) with a top-level `let`,
  `const` or `class`: node 22 runs a `.js` file as the body of a function with those parameters, the declaration
  fails there, and node then runs the file as an ES module. A text that parses as a script stays one otherwise,
  also when it calls a global named `await` (`await (f)()`), as in node, which then throws for the undefined
  `await`. Such a module needs a `.mjs` name or module syntax to be read as one.
  Untwist decides between script and module from the file extension and the text only: it does not read the
  `"type"` field of the nearest `package.json`, so a `.js` file under `"type": "module"` (or a `.js` file with
  module syntax under `"type": "commonjs"`) is processed as node would process it with no `package.json`. Name such
  a file `.mjs` or `.cjs`; the CLI has no flag that sets the goal.
- **An input that node rejects with a SyntaxError is passed through unchanged, with an error.** This covers the
  early errors oxc's parser and semantic checker report (a legacy octal literal or escape, `with`, `delete x`, an
  assignment to `eval` or a duplicate parameter in strict code, a redeclared `let`, an undefined label, ...), a
  `.mjs` input that does not parse as a module, and a `.js` input that redeclares a wrapper name as above and does
  not parse as a module either. Untwist does not deobfuscate such a text, since node never runs any of it.
- **Known gap: the compact print style writes `c < /r/` as `c</r/`.** That is valid JavaScript, but TypeScript
  rejects it in a file with JSX syntax. Only a program that prints through `untwist_core::print` with
  `PrintStyle::Compact` sees it: the CLI, the playground and the `untwist` library print the pretty style.
