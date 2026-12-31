# Safe and unsafe lanes

By default Untwist runs in the **safe lane**. A rewrite is made only when it can be proven from
the program text. A string-array call is decoded only if nothing in the program can change what
the decoder returns at that point: no patched built-in it relies on, no alias that reaches the
array or decoder before the rotator runs, no code that is built at run time from strings. When
the proof fails, the call stays in place and the report says why. The output behaves like the
input.

The safe lane rests on a few stated premises about code it cannot see. One input file is a closed
program. Several classic scripts given in one run share one global scope, as scripts on one page
do: a top-level `var`, function, `let`, `const` or `class` of one is treated as read and written by
the others when another input names it (a free reference or a top-level declaration of its own) or
reaches globals through a computed key or code text, and is then not inlined away, removed or
renamed, in both lanes; a string array, decoder, decoder alias or protection named that way is kept
and nothing is decoded through it. A built-in name (`eval`, `String`, `atob`, ...) that another input declares at its top level, assigns as a bare name, sets as a property of the global object (`this.X =`, `globalThis.X =`, `window["X"] =`, a definer such as `Object.defineProperty(globalThis, ...)`), or declares or assigns in a code text it runs (`eval`, `(0, eval)`, `Function`, a timer string) is not the built-in for any input, so no fold relies on it. A global-object write with a computed key, or a code text that is not a literal, counts for every name. In the default lane an input whose own built-in scan is not clean (it uses a built-in, the global object or a code runner outside the listed harmless shapes, or patches a built-in member) counts for every name of every input, and no input folds a built-in call (`" x ".trim()`, `["a", "b"].join("")`, `String.fromCharCode(...)`) unless the built-in scan of every input is clean. In the default lane a top-level binding of one input that another input names (assigns, redeclares, reads, or uses as a key) is not read from its initialiser when the first input is judged, so a key, holder, member name, field or element another input may rewrite counts as unknown; a call on a value that comes from another input's function is judged as a possible code runner; and `new F()` is a fresh object only when `F` is used only as a callee and its `prototype` is never assigned anything but a plain object literal. A refusal for this cause names the input, and the line when one statement is the cause. The default lane also assumes no input hands code text to a DOM API that evaluates it (`document.write`, a `javascript:` URL, a script element's text, an event-handler attribute string). Renaming never renames a classic script's top-level bindings in the safe lane. Under `--unsafe`,
when two or more classic scripts are given or another input may observe the global object's
names, they keep their names too (`--rename unique`, whose counter is shared by every input,
still renames them when only other scripts are the reason), and no input's new top-level name is a
name another input binds at the top level, reads free or uses as a key. Inputs that share no names
come out as they would alone. A module (a file with `import`, `export`,
`import.meta` or top-level `await`) is closed apart from its exports. Code from outside the file
(`require` results, host functions, scripts not given to Untwist) writes no built-in. A literal `require("node:path")`, `require("path")`, `require("node:url")` or `require("url")`, or a static import of one of them, returns node's own module, and a call of one of its listed exports returns a primitive or a fresh value, never the global object (the default lane uses this only for a never-written binding of the real `require`, or of a webpack external left as one, that is read for nothing but listed exports). It also does not depend on
the names the obfuscator picked for the string array and its decoders, because that code was
written before those names existed. So when such code is handed a value that may hold the global
object, the machinery can still be removed. Outside code that prints that value still counts as
observing it (`require("util").inspect(globalThis)` keeps the machinery). A removal that relies
on this premise says so in the report (`the machinery was dropped under the outside-code
premise`). Nor does any code give `Object.prototype` an accessor for a key the obfuscator
generated, so storing an object under such a key runs no code. Nor does any code give
`Object.prototype` a property, data or accessor, named like a module id, a chunk id or a require
request of a bundle whose runtime looks modules or chunks up in a plain object (webpack 4 and 5
and their chunks, browserify, Parcel, Turbopack): such a runtime would find that property in its
`{}` cache, module map or installed-chunk table instead of the module or chunk, while the written
files are loaded by node; unpacking does not check for such a write. Nor does any code replace `Function.prototype.call`, `apply` or `bind`:
those runtimes start their modules through `.call` (webpack 5 only where a module uses `this` as its
exports), which node's loader does not use for a written file. Nor does any code reach node's
module objects or loader through `process` taken as a value (`var p = process; p.mainModule`,
`globalThis.process.mainModule`): a module that names `process.mainModule`, `process.getBuiltinModule`, a
computed member of `process`, or requests the `module` or `process` built-in is not split, but an
alias is not followed, since most bundles pass `process` around. And
no value the program tests is `document.all`, so `x != null ? x : y` becomes `x ?? y`: the two
differ only for that object, which compares loosely equal to `null` without being nullish. Nor does any code read a function's caller through `.caller`, `arguments.callee.caller` or a stack frame (`Error.prepareStackTrace` call sites with `getFunction()` or `getFunctionName()`) to observe which function called it (the non-standard `Function.prototype.caller`; strict code cannot): inlining a control-flow object's call proxy removes the proxy's frame, so such a read would see the function that held the call instead of the proxy, and a function that becomes an arrow function is seen without its `prototype`. The default lane also assumes obfuscator.io's self-defending check would pass on the input: removing the trap may make an input that would trap (for example one reformatted after obfuscation) run normally. It decodes js-confuser's concealed strings the way `TextDecoder` reads them, so it assumes the host has `globalThis.TextDecoder` (node 11 and later, every current browser), which is the branch js-confuser's `bufferToString` takes there. It removes a js-confuser integrity check (a function that hashes another function's source text and hangs on a mismatch) only after hashing that source text itself and finding the expected value, and only when no code but the check itself can reach the property the check caches its hash under: the function that holds the property is only called there, or named in a `typeof`. Otherwise the check stays, and where the output would change the hashed text the input is passed through. It removes js-confuser's tamper-protection probe (a function that deletes an array's `length` and hangs if that throws) only from sloppy code, where the delete returns `false` and the probe does nothing, and removes the native-function check the probe clears only when nothing else names it or reaches it through the global object or code text. It does not assume an obfuscator.io domain lock would pass: the lock reads the host's `document` and `location` and enumerates the global object's names, so the default lane keeps it, the protections registered with it and the machinery it can see, and says so (`a domain lock was found …`); `--unsafe` assumes the lock passes and removes it. The default lane keeps a protection that may still run, one it cannot read or prove inert (a self-defending callback is inert only when the built-in scan proves that nothing in the program can replace a built-in member the callback calls or read the RegExp legacy statics its searches change), and when that is a block registered through a call controller or a debug-protection timer it keeps every block registered that way and every debug-protection timer with it, including another layer's console silencing, because removing one layer's silencing and keeping another's changes what the program prints, and removing the silencing and keeping a timer, or the reverse, changes what it prints or whether it keeps running. It assumes the host clock reads a year from 0 to 9999, so the separators and `GMT` in node's `Date()` text sit at fixed positions and JSFuck's `G`, `M` and `T` decode. Untwist also assumes no debugger or inspector session changes the program's values while it
runs; every lane and every proof rests on this.
[`docs/known-divergences/deobfuscate.md`](known-divergences/deobfuscate.md) lists every
premise.

The safe lane never changes the `name` of a function or class unless you ask for renaming. Built-ins
and the host read `name` with no key in the program (`Error.prototype.toString`, WebCrypto
algorithm objects, DOM sinks), so whether a program reads names cannot be decided from its text:
every pass and every unpack rewrite keeps each function's and class's `name`, writing
`(0, function () {})`, `{ old: fn }.old` or `let renamed = class old {}` where a value would
otherwise gain or lose one, and leaving the code as it was (or the bundle whole) where no such form
exists. With `--rename` (any mode), a function's or class's name, and anything derived from it
(`Error.prototype.toString`, host APIs reading `name`), may change: renaming the binding that gives
the name is what was asked for. The renamer still keeps, as a best effort, the name of a function or
class when it sees the file read `name` (`.name`, a computed key that is not a number, a numeric
loop counter or a literal naming another property, reflection, copies of own properties, code text),
but that is not a promise. The other passes keep names under `--rename` as they do without it, so a
function a pass moves keeps the name it had.
[`docs/known-divergences/rename.md`](known-divergences/rename.md) has the details.

The **unsafe lane** (`--unsafe`) makes the assumptions webcrack makes: built-in objects are not
patched, even when the program visibly patches one (so `let o = {}; o.a = 1;` becomes `let o = { a: 1 };`
also when `o` is written again elsewhere: no setter or read-only key on `Object.prototype` can be in
the way), a direct `eval` declares, reads and writes no
local variable (the lexical passes still refuse a program whose `eval` may), a built-in prototype that
the program reaches through a value it reads (`[].__proto__`, `o[key]`, `Reflect.getPrototypeOf(x)`)
is not patched through that value, no code observes a classic script's top-level `var` or
function through the global object or by its name other than in the ways the scan sees (so
renaming may rename them; the safe lane never does). The scan sees property reads off the global
object and code built from text: a literal text that names a top-level binding, a text that is
not a literal, or a text that may hand back a code runner (`Function("return eval")()(s)`,
`Function("return Reflect.set")()`, a `constructor`, a timer) keeps every top-level binding's name, `let`, `const` and `class`
included, as does a read of the global object by a key the scan cannot resolve, and no new
top-level name is a word that a string of the file spells, also when the string is joined
through a constant binding (`Function("return typeof a")`). A value read by a key the scan
cannot resolve is not taken to be a code runner, so calls made with it are not judged as code
text (a runner read by name or by a key the scan resolves still is); the scan of the code in
front of a transpiler helper relies on this too
([untranspile](known-divergences/untranspile.md)). No code observes or
replaces the obfuscator's machinery, protections or decoder aliases through the global object,
reflection or global code text (so a top-level string array, decoder, decoder alias,
self-defending or debug-protection binding of a classic script is removed, and calls through it
are decoded, even when the program enumerates or tests the global object's names, reads or writes
them by key, through `Object.assign`, `Reflect.set`, `Object.defineProperty` or a loop over keys,
or runs code text through any runner, `(0, eval)`,
`Function`, a timer string, or a runner that code text hands back such as
`Function("return eval")()(s)`). A string-array rotator is assumed to reach its checksum, so a
unit no call uses is removed even when its rotator would loop forever, and the output then finishes
where the input hangs. A decoder with an effect of its own (it logs, counts or writes) is not covered: its unit stays. So does the unit of a rotator that Untwist cannot follow to its end when the text of its decoders does not rule out an effect (a write to anything but their own variables, or a call not known to have none, as in a decoder that caches its results), and one reached after the input's shared step budget for this check is spent. An argument of a decoder wrapper call runs no code and throws nothing when it is coerced (an object with its own `valueOf`, a Symbol under `+`), so the output may drop that coercion (when the wrapper does not use the parameter), repeat it (when the wrapper uses it twice) or run it in another order; a name no declaration binds, a `let`, `const` or `class` binding that may be read in its dead zone and a parameter read inside its own parameter list still keep the call. No function declared in a block or directly in an `if` clause
overwrites a decoder alias, a decoder wrapper or a constant used as a decoder argument through
Annex B hoisting, and no direct `eval` redeclares one in its own scope (`var d = dec;
{ function d() {} } d(1)`, `var d = dec; if (1) function d() {} d(1)` and
`var d = dec; eval("function d() {}"); d(1)` are each decoded as a call of `dec`). No other
module calls an exported function of an obfuscated module before that module's own top-level code
has finished, as a file it imports can do when it imports the module back. This is assumed only for
string-decoder machinery: the decoder, wrappers around it, aliases of either, an object that holds the
decoder, the string array and its rotator. Ordinary code of the same shape, an array read by a function
that returns the element at its argument (`function pick(i) { return words[i]; }`), counts as such an array. An
early call that reads an alias throws in the input, and one that runs before the rotator gets
another string; the output returns the decoded string. The default lane keeps the machinery there
([deobfuscate](known-divergences/deobfuscate.md)). No code reads the RegExp legacy statics (`RegExp.$1`, `lastMatch`, `input`, ...) after a removed self-defending callback's regexp searches, or a decoded string decoder or its rotator, would have changed them; the default lane keeps the block, or the decoder, when the program may read them. A few passes that rest on
heuristics are allowed to run. These are `template-literals` and JSX reconstruction (`jsx`, `jsx-new`).
No code reads the `name` of an anonymous function or class, so the unsafe lane drops the
`(0, function () {})` forms the safe lane writes, and such a function may take the name of the
binding or property it is assigned to (a js-confuser control-flow scope member lifted to a `let`
gains that member's name).
Apart from a js-confuser integrity check itself, no code reads, lists or sets the property that check
caches its hash under on the function it guards, and that includes the code it guards in that same
function (`Object.keys(arguments.callee)` beside its `return`) (a key js-confuser generated; a check whose key the file names
anywhere else stays), so the unsafe lane also removes the check where that function is used other
than called; nothing else about the function is assumed.
No code reads the `length` of a function whose parameters js-confuser's variable masking turned into
one rest array (`function f(...a) { a.length = 2; return a[0] + a[1] }`), so the unsafe lane gives
every such function named parameters and locals back, which changes its `length` from 0; the
default lane does so only for a function that is never used other than called, and only when no
code may give `Array.prototype` an element the rest array would read through a hole.
No call the scan cannot see passes a value into a parameter that js-confuser's string concealing
took for a getter or decoder (`function f(a, g) { if (!g) { g = function (i, n) { ... } } }`), so
the unsafe lane decodes that getter's calls also when `f` is a method or is passed around as a value;
the default lane does so only when `f` is never used other than called without those arguments.
Under `--unsafe`, js-confuser's concealed strings are also decoded when control flow flattening moved
their getters, decoders and `bufferToString` into functions bound to `let` names: the lane's
premises that the obfuscator's machinery is not observed through the global object and that the
built-ins are not patched let the getGlobal result stand for the global object and its `TextDecoder`.
AfterPack's light preset wraps the program in arrow functions whose arguments spell
`String.fromCharCode`, `split`, `map`, `join` and `charCodeAt` out of coercion characters
(`({}+"")[12]`), and its string decoders read those built-ins each time they run. The default lane
decodes them only when the built-in scan, run on the program as it reads once decoded, proves that
nothing in it can replace a built-in, and only when no statement but bare declarations runs before
the wrapper. For that scan only, AfterPack's built-in helpers (`((G) => ((rc) => (c, a) => rc(c, a))(G
&& G.construct))(globalThis.Reflect)`) are read as the built-in they forward to, `Reflect.construct`
of an array literal as `new`, and `RegExp` of string literals as `new RegExp`: a program that
writes the built-in after the helper captured it shows that write to the scan either way; the unsafe lane decodes them on its premise that the built-ins are not patched.
The decoders read nothing but their parameters and their own locals, so in that scan a write to
the global object counts only under a key that names a built-in, a global-object alias
(`window`, `self`, ...), `__proto__`, or a key it cannot read; `globalThis.greet = greet` does
not keep the strings. The scan also reads a constant whose value is a decoded string through
literal conditionals, `0 || x` and `(0, x)` as that string, `[x][0]` and `([x] || [n])[0]` as `x`,
and `true ? a : b`, `0 || x` and `1 && x` as the operand they take.
Both lanes then drop the wrapper and write `globalThis` for its global-object parameter when no
binding named `globalThis` exists and nothing assigns or deletes it, as a name or as a property of
that parameter, of `this` or of `globalThis`; a computed key counts unless it is a string literal
or a constant whose string value the scan knows, a literal or a decoded string, other than
`"globalThis"`. Engine messages print the source of a callee that is
not provably a function, a `new` target, a tag, a spread or iterated value and a destructured
source (`G8(...) is not a function`), so a decoder call there stays a call, and the wrapper with
it, unless every call whose printed callee holds it provably reaches a function: a method that
`String.prototype` or `Array.prototype` has (`padStart`, `split`, `map`, `join`, ...), named by a
constant key, on a decoded string, a string or array literal, or the result of such a call whose
type is known (`[1, G8("x")][G8("map")](f)[G8("join")](",")`); `split`, `match`, `replace` and
`replaceAll` have a known type only when their first argument is absent, a string, a regex literal
or a `RegExp` made from strings by AfterPack's forwarding wrapper
(`((rc) => (p, f) => rc(p, f))(globalThis.RegExp)`, also boxed or behind opaque tests, which this
proof reads with the opaque values the fold below proves), since another value may take the call
over through `Symbol.split`, `Symbol.match`, `Symbol.replace` or an own `exec`. The default lane relies on the
built-in scan that already gates the decode; a callback the method rejects is reported by value
(`number 5 is not a function`), not by source. The parameter is written as `globalThis` in a
failing callee too, so an engine message may quote `globalThis.note` where the input's quotes
`Q.note` ([deobfuscate](known-divergences/deobfuscate.md)). Decoding runs the decoders once per distinct call
text, all calls of one envelope share one evaluation budget, and a call that exhausts it ends
decoding for the calls after it.
The medium and harder presets put that wrapper inside an arrow called without arguments and give
the decoders extra numeric key parameters (`eH("I-zaKN)", 526465, 344619)`); once the opaque value
and key below are folded, the arrow holds only the wrapper call, and both lanes decode and unwrap
it the same way. The folded opaque tests leave conditionals with literal tests around that call, its
callee and single decoders (`true ? (false ? 656 : (bM, SI) => {...})(..., true ? (U6) => ... : 0) : 0`);
both lanes read such a conditional as the branch its boolean or number test takes, and drop it with
the wrapper. A test that is not a literal keeps the wrapper.
When a read of the opaque value stays because the engine would print it (below), its statements stay
in front of the wrapper call; both lanes then decode and unwrap the call in place behind them, and
fold the opaque value once more with the strings decoded. A callee then counts as a function when
it is a binding assigned a function once, by a statement that every read follows in the same
statement list and function, when no declaration writes it too (an initialiser, a `for-in` or
`for-of` head, a pattern) and it is not a parameter of a sloppy function with simple parameters,
which `arguments` may write (a top-level binding only under `--unsafe`, when no other input names
it, nothing writes the global object under its name or under a key the scan cannot read, and the
global object appears only as the object of a member that is not one of its own aliases:
`globalThis`, `window`, `self`, `global`, `this` where it may be the global object, read as a
value or through `.globalThis`, `.window`, `.self`, `.global`, `.frames`, `.parent` or `.top`,
keeps the read, and so does a call of one of its members, which hands it over as `this`, unless
the member is a built-in function that ignores it: `parseInt`, `String`, ...; a class's `extends`
expression and computed keys count with the `this` around the class), or, under `--unsafe`,
`globalThis[k]` with `k` a constant string that names a callable built-in.
AfterPack's medium preset opens a function with a counter and its incrementer
(`let Fv = 0; const ug = () => Fv = Fv + 1 | 0;`) and routes values through arrow calls that copy
them from parameter to parameter, stepping the counter between copies. Both lanes drop the steps
when nothing else reads the counter and every call of the incrementer stands alone as a statement
or a discarded comma operand, then drop the counter. An arrow call with no arguments whose body only
copies a value between its own parameters and locals becomes the value when nothing in it reads
those names; the default lane keeps the call when the value is an anonymous function that would
lose the name of the parameter it was assigned to, which the unsafe lane's name premise allows.
The same function then computes an opaque value from `globalThis.undefined`, `NaN` or `Infinity`
(`i3 = +globalThis.undefined >>> 4`, or a branchy expression over `i3` itself while it is still
`undefined`) and a key from it (`m = i3; m = m * 4885 + 34609 >>> 0; ...`). These properties
cannot be changed, so when the leading statements of the function are only such arithmetic, both
lanes compute the values, write them for every later read when nothing outside those statements
assigns the names, and drop the statements. Both lanes need the global `globalThis`, not a binding
of that name; the default lane also needs the function to be an arrow called as the program's first
statement after bare declarations, or the built-in scan to prove that nothing in the program can
replace the global `globalThis`; the unsafe lane takes that from its premise that the built-ins are
not patched. A parameter, `arguments` or a name a sloppy block function may overwrite is never
taken for such a value. Engine error messages print the source text of a callee, a `new` target,
an iterated value and the source of an array or object pattern (`m is not a function`,
`Cannot destructure property 'a' of 'm' as it is undefined.`), so both lanes keep a read there, and the statements
it needs, unless the call provably reaches a function: one declared or bound to a function
literal, or, in the unsafe lane, a built-in such as `RegExp`, `isNaN` or `Reflect.construct`, or
the function a call of the built-in `Function` returns. The counter
steps above stay in such a place for the same reason; the counter's other steps still go, since
nothing reads the count. The unsafe lane takes as a premise that no code reads how such a message
spells the opaque test, an opaque predicate pick or a copy chain, so it folds `k ^ C || x` to `x`,
picks `y` from `((k * (k + 3) % 2 | 0) !== 0 && [x] || [y])[0]` when the key's value makes the
test false, and collapses a copy-chain call in a callee, a `new` target, a spread, a `for-of`
source or a destructuring source too: the same error is thrown at the same point, and only its
quoted text changes (`b[sk] is not a function` for `((k ^ C) || b)[((k ^ C) || sk)] is not a
function`). A pick that is itself the callee keeps its array, which is the call's `this`, and so does
the operand of `typeof` or `delete`. A
tagged template's tag and a `yield*` operand keep the read in both lanes.
A conditional in one of those places prints as `(intermediate value)...` whatever its test, and a
`for-of` prints a literal-test conditional that way but not one whose test is a read, so no lane
folds a conditional there (only a callee that picks a function literal or a declared function
nobody writes, and only when the call's own result is not printed in turn: `g()()` or
`g().c()` print `g(...)`), and the opaque read in the test of a conditional a `for-of` iterates stays.
A `||` or `&&` there prints its own source (`(0 || u) is not a function`), and so does one nested in
a printed member key, operand or array, so no lane folds it either, under the same callee rule; a
`new` target folds only to a plain function or class literal. The unsafe lane, which assumes the built-ins
unpatched, still folds one inside a string that calls a `String` method (`(a ? "x" : "y").includes(c)`)
or inside an array literal that is iterated, destructured or calls an `Array` method, since none of
those can throw there, unless the method call's result is itself called, constructed, iterated or
destructured, which prints the call (another such method of the string or array it returns,
as in `[a ? x : y].map(f).join(",")`, is still fine).
With the opaque value folded, the medium and harder presets' state machines
(`let s = 2; while ((s ^ 0) !== 3) s = (s ^ 0) === 1 ? (b(), 3) : (s ^ 0) === 0 ? (a(), 1) : ...`)
are plain sequences. Both lanes replace the loop by the branches' statements in the order the states
run when the state starts at a number, every branch ends in a number, a choice `c ? 4 : 7` between
two numbers or an arrow called at once that only throws, no state can be reached again and
nothing but the loop reads or writes the state, which is a `let` or `var` inside a function and
not one of its parameters (`arguments` would see it). A choice becomes an `if`, whose arms meet
again at the nearest state both reach, a throwing branch becomes `throw`, and a state that ends the
loop from inside an arm becomes a `break` out of a labelled block around the whole machine; a
graph that would need a state written twice keeps the loop. They
look once, and only in a program whose opaque value they have just folded.
The same presets write loops as calls of helpers that run a step arrow until it returns a sentinel
(`const U = [][0], C = {}, B = {}`; `for`, `while`, `do`, `for-in` and `for-of` helpers) or as a
self-applied arrow under a trampoline (`run(((d) => d(d))((r) => i < n ? ... : U))`). Once the
helper or the dispatcher is recognised exactly, the cleanup stage (once, and only in a program
whose AfterPack strings or opaque value were just undone) writes the loop back with
`continue` for `C` and `break` for `B`, when every value the step returns is one of the sentinels
(a block-bodied step may end in `if (...) { ...; return x; } else { ...; return y; }`), it writes
no parameter and declares no `var` or function, and drops the helpers and sentinels nothing reads
any more. A loop that returns from its function is written `const R = each(...); if (R !== U)
return R[0];`, its step returning `[v]`; when `R` is a `const` or `let` read only there, the pair
becomes the loop with `return v` in the step. A call is kept when it may run before the helper and
sentinels are initialised (it must come after their declarations and inside the statement list
that holds them, so not in a later `switch` case, and when it sits in a function declared directly
in that list, which is created before the list runs and may be called from it, the list must not
be a `switch` case, whose function declarations a case test or another case can call first, and
every statement up to them must run no code and so throw nothing: an assignment there counts only
when its target is a `var`, a parameter or a `let` declared before it in that list; a function
or arrow made by a later statement, such as a bundle's module function, exists only once they are
initialised), when the moved arrows name `yield` or `await` or hold a
label, or when the `next` arrow of a counted loop makes a closure. A `for-of` over anything but an
array or string literal iterates a `const o` holding the value, so a value that is not iterable
still reports `o is not iterable`; a top-level helper or sentinel that another input names is not
dropped. A helper bound as `(0, (t) => ...)`, which the default lane keeps so the
arrow does not take the binding's name, is recognised the same way. The default lane needs the built-in scan to prove that nothing writes
index 0 of `Array.prototype` or `Object.prototype`, so `U` is `undefined`; as for the decoders,
that scan reads AfterPack's built-in helpers as the built-ins they forward to, and also reads a
`const` bound to a string literal as that string. The unsafe lane takes it from its premise that
the built-ins are not patched.
A Closure Compiler class (a constructor joined to its parent by `$jscomp.inherits`) is only
constructed, its constructor and methods are called with an object as `this` and none of their
writes fails silently, and no code lists its keys, inspects it or reads `superClass_` through a
value the scan does not see, so the unsafe lane writes it as a `class`; a call without `new`, a
`for...in` loop or a constructor or method that strict code would run differently keeps it.
A Closure Compiler generator (`$jscomp.generator.createGenerator`) or async program
(`asyncExecutePromiseGeneratorProgram`) becomes a `function*` or an `async` function under the
same generator and async assumptions as the other compilers' helpers: no code inspects the
generator object, and no code depends on how many microtask ticks an `await` takes.
A Closure Compiler template object becomes a tagged template under the unsafe lane's assumption
that no tag lists the keys of its strings or compares `strings.raw` with `strings`.
`dead-code`, which deletes branches behind constant comparisons, runs in both lanes.
`fold-pure-calls` also folds calls to a pure helper that is passed around as a value or that the
program could rebind through a key it cannot resolve.
A Metro bundle whose file does not hold Metro's own `__d`/`__r` runtime is unpacked on the trust
that those names are Metro's.
A function's caller (`.caller`, `arguments.callee.caller`, a stack frame's `getFunction()`) is
the bundle's own function in the bundle and node's module wrapper in a written file. The safe lane
splits a bundle only when no code can see that frame: every function in the bundle's input is
strict code and every written module file is strict (an ES module, or a file that starts with
`"use strict"`), because V8 gives `null` for the caller of a function called from strict code and
`undefined` for `getFunction()` on strict frames. Bundles with sloppy code, which covers most
webpack 4 and CommonJS bundles, are kept whole in the safe lane. The unsafe lane assumes no read
of a function's caller or arguments reaches a bundled module's function and splits them anyway.
The unsafe lane also splits a bundle whose modules import files given beside it, on the premise
that the inputs given beside a bundle are the files its relative imports load and that the bundle's
input is not imported back by name; the safe lane keeps any bundle with a relative `import()`,
`import` or `export … from` whole. It assumes no code text (`Function`, indirect `eval`, a timer
string) reaches `import()`, node's module objects or loader, and that the program does not read its
own file name or the main module's path (`import.meta.url`, `__filename`, `require.main`,
`process.argv`); the safe lane refuses those. Both lanes assume no code reads file names out of a stack trace (`new Error().stack`).
An input that may read its own file is passed through unchanged in both lanes, since any rewrite
changes the bytes it reads (a self-hash such as BLA's `selfSeal` would then throw): one that reads
its own path (`__filename`, `import.meta`, `require.main`, `module.filename`, `process.argv[1]` and
the like, also through variables and properties that hold it and forms of the same path such as
`new URL(...)`, `path.resolve(...)` or `.replace(...)`) with a call that reads a file
(`readFileSync`, `openSync`, `createReadStream`, `stat`, `fetch` and the like, or a function that
passes its parameter to one) and lets what it read reach anything but a statement of its own or an
unread variable, or that names its own path to a copy or a command (`copyFile`, `exec`, `spawn` and
the like). Running its own text again (`vm.runInThisContext(fs.readFileSync(__filename))`) or node
on its own path does not count, except that the first does for an input taken as CommonJS. A
path spelled out that ends in a script extension (`.js`, `.cjs`, `.ts` and the like, also
`__dirname + "/main.js"`) and `process` taken as a value (`var p = process`, `f(process)`) count as
its own path when the input reads a file. Both lanes assume no code reaches its own file another
way (a path spelled out without a script extension, or held in a variable where nothing else names
its own path, the CommonJS wrapper's `arguments`, a code text Untwist cannot read).
An input is taken as an ES module, as node 22 takes it, when it is named `.mjs`, when its own text
(before any pass runs) does not parse as a script but parses as a module (`import`/`export`,
`import.meta` or a top-level `await x`, also in code a later pass removes), or when it declares
`require`, `exports`, `module`, `__filename` or `__dirname` with a top-level `let`, `const` or `class`,
which node's CommonJS wrapper does not allow. A `.cjs` input is always CommonJS, as in node: its
top-level names live in node's module wrapper, so they are neither properties of the global object
nor shared with other inputs, and a top-level function or literal data declaration nothing reads
is removed (`unread-decoys`). The same pass removes a `var` that is declared once with a literal
value and then only ever assigned literal values in statements of their own, with those
assignments: inside a function in both lanes, at the top level of a CommonJS or module input in
both lanes, and at the top level of a classic script only under `--unsafe`, when no other input is
given and the program shows no way to reach the global object by that name; an input whose own level reads `arguments`, `new.target` or `eval`
is treated as a script or CommonJS. `--source-type script|module|commonjs` picks the goal for
every input instead of the extension. Any
other `.js` input is a script or CommonJS, also one that parses only by calling a global named
`await` (`await (x)`). Untwist decides between script and module from the file extension and the
text only: it does not read the `"type"` field of the nearest `package.json`, so a `.js` file under
`"type": "module"` (or a `.js` file with module syntax under `"type": "commonjs"`) is processed as
node would process it with no `package.json`; name such a file `.mjs` or `.cjs`. An input that
node 22 rejects with a SyntaxError is passed through unchanged with an error: an early error (a
legacy octal literal in strict code, an invalid regular expression pattern, a parenthesised
destructuring target), syntax node 22 does not read (`using`,
decorators, `accessor`, `import defer`/`source`, `assert` import attributes, regular expression
modifiers and repeated group names), and `<!--` in module code. Only the checks that a corpus of
probes run against node 22 shows node also makes refuse an input, so for example a legacy octal
literal directly in a sloppy file's class body, which V8 accepts, is read. An input that node runs
but untwist's parser cannot read (a call as an assignment target, `for (yield of ...)`) is passed
through unchanged with an error that says so, and a function declared directly in an `if` beside a
same-named `let`, `const` or `class` is passed through unchanged because untwist's binder does not
model its scope. The module code of a
bundle in an ES module input is strict, so its written module files get `"use strict"` (or are ES
modules themselves), and when the passes remove the only module syntax of such an input, its
output ends with `export {};` so that node still runs it as a module.
This decodes more on aggressively protected code. It is the right choice when you trust that the
input does not tamper with the runtime, and the wrong one for code written to fool analysis.

Every deliberate difference from webcrack is listed, with the reason, in
[`docs/known-divergences.md`](known-divergences.md), where webcrack is called the reference
deobfuscator.

[`docs/guarantees.md`](guarantees.md) sums up what each lane promises and the premises it
rests on, lists the gates that check the promise against node, and says what every note and
refusal in `--report` means and what you can do about it.
