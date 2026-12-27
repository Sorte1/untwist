# Proven types

`--types` (or `--types=jsdoc`) keeps JavaScript and adds `/** @type */`, `@param` and `@returns`
comments; `--types=ts` writes the output as TypeScript (`.ts`, or `.tsx` when JSX is left). It is
experimental and off unless you ask for it. An annotation is written only when untwist proves
that every value the position can hold, on every run, has that type; everything else stays as it
was. `number` includes `NaN` and `-0`, a literal type is never `NaN` or `-0`, and no annotation is
ever `any` or `unknown`.

What it proves: literals and the closed set of values a local binding is written with, the results
of operators, function returns (an `async` function's as `Promise<…>`), the parameters of a
function whose every call is visible, and the results of built-ins such as `Math.floor`,
`parseInt`, `"".slice`, `[].join`, `/x/.test`, `new Date().getTime()`, `new Map().size` or
`Object.keys(o).length`. A built-in result is typed only when the built-ins scan proves that no code
in the run patches the built-ins it relies on (a whole prototype for arrays, typed arrays, maps,
sets, dates and regular expressions), the run loads no code it does not hold and names no global
outside a short allow-list, and, for a method of an array, map, set, date or regular expression,
the object is made right there or held by a binding that is never written and only ever used
through methods that hand it to no other code (`.length` of an array needs only that the binding
holds an array). A strict function (module code, class code or code under `"use strict"`) takes
its parameter types from its visible calls: `.caller`, `.arguments` and the stack-trace API never
hand one out. A sloppy function does too when, beyond that, the run loads no outside code, has no
`this` that can be the global object, and reads no frame through any value; a write through its
mapped `arguments` (`arguments[0] = v`, `arguments[1]++`) joins that value into the parameter,
and any other use of `arguments` than `.length` or a read at a literal index leaves its parameters
untyped. A function is never treated that way when it is exported, is called with a spread, or is
reached any other way, and no function at all when any input or module of the run can read a
function's frame (`.caller`, `.arguments`, stack-trace functions, a `with` statement, or code text
that could). Under `--unsafe` the types take that lane's premises: built-ins are not patched and
no code outside the run reads a frame, so built-in results and sloppy parameters are typed also
when the run names host globals or loads other code.
A direct `eval` (also through a local binding named `eval`) leaves untyped every binding it can
reach, and in sloppy code it also turns off the types that rest on global names it could shadow
(`undefined`, `NaN`, `Infinity`); a constant-string `eval` that only reads leaves out only the
names it reads. A `with` statement leaves the file untyped, and so does an object literal with a member whose
computed key is `Symbol.<name>` (tsc 7.0.2 reports the type errors around such an object only in
part, and differently from run to run, until a type is written); an operator result is typed only
when every operand is a proven primitive. Script-level `var`s, exported
bindings, objects, arrays, classes and the DOM get no types; an array, map or date is used
only to type the results read from it.

Every proven type is written, also when TypeScript would infer it anyway, unless writing it would
give the TypeScript checker a new error (for example a literal type compared with a value outside
it, which the checker narrows away), so the annotated file checks no worse than the untyped
output under `strict` with `noImplicitAny` off. `--report` counts the annotated positions, how
many of them TypeScript infers anyway, and the refused ones. The flag cannot be combined with
`--source-map`.

A file is written as `.ts` only when its TypeScript parse, stripped of the annotations, is the same
program as its JavaScript parse (`a < b > (c)` is a comparison in JavaScript and a generic call in
TypeScript) and it uses no name node's type stripping rejects (`await`, `yield` as identifiers);
otherwise it keeps its `.js` name and is written untyped. CommonJS files (free `require`,
`module` or `exports`) keep `.js` under `--types=ts` and stay untyped; `--types` (JSDoc) types them.
When split ES modules become `.ts`, the `import`, `export … from`, `import()` and `require`
specifiers that name them are rewritten to the new names, so the tree runs under node's type
stripping and checks with `allowImportingTsExtensions`. When a module loads another by a computed
name, or uses `require` other than as a call with one literal, or `import.meta`, every file keeps
its `.js` name and its untyped text. With `--single-file`, the joined file is TypeScript only when
every part is; otherwise every part is written untyped.

The types run after every other stage, on the final text, so they describe the program untwist
prints. The checks behind this live in `crates/untwist-types/tests` (one row per hazard), in the
node run of the fixtures with every annotation turned into a runtime check, and in
`tools/types-check`, which runs the pinned `tsc` over every annotated fixture output against the
same text without annotations and fails on any new diagnostic. It runs `tsc` three times on each
side (`TYPES_CHECK_RUNS` sets the count) and compares each annotated run with its own plain run,
so a new diagnostic in any one run fails the check, and more runs can only find more.

Known limitation: tsc 7.0.2 may report fewer diagnostics for unannotated code whose types carry
well-known-symbol keys (`[Symbol.iterator]`, `[Symbol.toPrimitive]`, ...), and which ones it drops
changes from run to run. A typed file can then show diagnostics that the plain file's run left out.
The annotations themselves are still true. A file with an object literal keyed by a literal
`Symbol.<name>` is left untyped to make this rarer, but an aliased `Symbol` or a copy of such an
object through a spread is not caught. See
[`docs/known-divergences/types.md`](known-divergences/types.md). `--against-js` also compares each
`.ts` output with the untyped output as `.js` under `checkJs`; the diagnostics it reports come from
renaming JavaScript to `.ts` (in a `.ts` file every parameter is required, an object literal gets a
fixed shape, and so on), not from the annotations, so they do not touch the promise that every
written type holds. JSDoc mode keeps `.js` and has none of them, which is why a bare `--types` and
the playground's first choice are JSDoc.
