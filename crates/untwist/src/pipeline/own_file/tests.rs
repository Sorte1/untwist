use oxc_allocator::Allocator;
use oxc_span::SourceType;
use untwist_core::parse::parse_with;

use super::{may_read_own_file, output_may_read_own_file, OwnRead, Recheck};

fn reads(text: &str) -> bool {
    let alloc = Allocator::default();
    let kind = match text.starts_with("import ") {
        true => SourceType::mjs(),
        false => SourceType::script(),
    };
    let parsed = parse_with(&alloc, text, kind);
    may_read_own_file(&parsed.program, false) != OwnRead::Clear
}

#[test]
fn a_self_hash_reads_its_own_file() {
    assert!(reads(
        "var t = require('fs').readFileSync(__filename); require('crypto').createHash('sha256').update(t);"
    ));
    assert!(reads(
        "if (require('fs').readFileSync(process.argv[1], 'utf8').length !== 912) throw 0;"
    ));
    assert!(reads(
        "import { readFileSync } from 'fs'; const s = readFileSync(new URL(import.meta.url)); check(s);"
    ));
    assert!(reads(
        "var s = require('fs').readFileSync(require.main.filename) + ''; if (s.indexOf('x') < 0) throw 0;"
    ));
    assert!(reads(
        "if (require('fs').statSync(module.filename).size != 4096) process.exit(1);"
    ));
    assert!(reads(
        "var self = typeof __filename === 'string' ? __filename : null; var p = self; var fd = fs.openSync(p, 'r'); fs.readSync(fd, buf);"
    ));
    assert!(reads(
        "var raw = function (p) { return fs.openSync(p, 'r'); }; var at = __filename; raw(at);"
    ));
    assert!(reads(
        "var o = {}; o.path = __filename; var t = require('fs').readFileSync(o.path); h = t.length;  if (h ^ 7) {} module.exports = t;"
    ));
    assert!(reads("fetch(import.meta.url).then(r => r.text());"));
    assert!(reads(
        "require('vm').runInThisContext(String(require('fs').readFileSync(__filename)));"
    ));
}

#[test]
fn derived_names_of_its_own_path_still_name_it() {
    assert!(reads(
        "const self = require('url').fileURLToPath(import.meta.url); const t = fs.readFileSync(self, 'utf8'); verify(t);"
    ));
    assert!(reads(
        "const t = fs.readFileSync(path.join(__dirname, path.basename(__filename))); verify(t);"
    ));
    assert!(reads(
        "const t = fs.readFileSync(require.main['filename']); verify(t);"
    ));
    assert!(reads(
        "const [, script] = process.argv; verify(fs.readFileSync(script));"
    ));
    assert!(reads(
        "const { filename } = require.main; verify(fs.readFileSync(filename));"
    ));
    assert!(reads(
        "fetch(new URL('', import.meta.url).href).then(r => r.text()).then(t => verify(t));"
    ));
    assert!(reads(
        "require('child_process').exec('sha256sum ' + __filename, (e, out) => verify(out));"
    ));
}

#[test]
fn a_hash_loop_over_its_own_text_compares_the_text() {
    assert!(reads(
        "var t = fs.readFileSync(__filename, 'utf8'); var h = 0; for (var i = 0; i < t.length; i++) h = (h * 31 + t.charCodeAt(i)) | 0; if (h === 5) go();"
    ));
    assert!(reads(
        "fs.readFile(__filename, 'utf8', function (e, text) { if (text.includes('x')) go(); });"
    ));
}

#[test]
fn a_copy_of_its_own_file_is_a_read() {
    assert!(reads("require('fs').copyFileSync(__filename, '/tmp/x');"));
}

#[test]
fn naming_its_own_path_without_reading_it_is_not_a_read() {
    assert!(!reads("console.log(__filename); require('fs');"));
    assert!(!reads(
        "require('fs').readFileSync(require('path').dirname(__filename) + '/data.json');"
    ));
    assert!(!reads(
        "require('fs').readFileSync(__dirname + '/data.json');"
    ));
    assert!(!reads("require('fs').readFileSync(process.argv[2]);"));
    assert!(!reads(
        "var [input] = process.argv.slice(2); require('fs').readFileSync(input);"
    ));
    assert!(!reads(
        "if (process.argv.length > 2) require('fs').readFileSync('x');"
    ));
    assert!(!reads(
        "typeof __filename === 'string' && require('fs').readFileSync('a.txt');"
    ));
    assert!(!reads(
        "import { createRequire } from 'node:module'; const require = createRequire(import.meta.url); require('fs').readFileSync('a');"
    ));
}

#[test]
fn a_path_resolved_against_its_own_url_is_another_file() {
    assert!(!reads(
        "var u = new URL(`/assets/draco_decoder.wasm`, `` + import.meta.url).toString(); fetch(u).then(r => r.arrayBuffer()).then(b => use(b));"
    ));
    assert!(!reads(
        "new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });"
    ));
    assert!(!reads(
        "const t = fs.readFileSync(path.resolve(path.dirname(fileURLToPath(import.meta.url)), 'data.json'), 'utf8'); use(JSON.parse(t));"
    ));
    assert!(!reads(
        "const t = fs.readFileSync(__filename + '.map', 'utf8'); use(t);"
    ));
    assert!(!reads(
        "const t = fs.readFileSync(fileURLToPath(new URL('../package.json', import.meta.url))); use(t);"
    ));
    assert!(!reads(
        "var loader = { load: function (url) { return fetch(url); } }; loader.load(new URL('a.bin', import.meta.url).href).then(b => use(b));"
    ));
}

#[test]
fn reading_its_own_file_without_looking_at_the_text_is_not_a_read() {
    assert!(!reads("require('fs').readFileSync(__filename);"));
    assert!(!reads("var unused = require('fs').statSync(__filename);"));
    assert!(!reads(
        "try { require('fs').statSync(__filename); } catch (e) {}"
    ));
    assert!(!reads(
        "require('child_process').spawn(process.execPath, [__filename], { stdio: 'inherit' }).on('exit', c => process.exit(c));"
    ));
}

#[test]
fn a_binding_that_only_shares_a_name_is_another_value() {
    assert!(!reads(
        "var s = (e, t, r) => () => { if (r) throw r[0]; }; fs.readFile(__filename, (e, r) => {});"
    ));
    assert!(!reads(
        "function load(module) { var t = fs.readFileSync(module.filename); check(t); }"
    ));
    assert!(!reads(
        "function f(__filename) { check(fs.readFileSync(__filename)); }"
    ));
    assert!(reads(
        "var __filename = fileURLToPath(import.meta.url); check(fs.readFileSync(__filename));"
    ));
}

#[test]
fn running_its_own_text_is_not_a_read() {
    assert!(!reads(
        "require('vm').runInThisContext(require('fs').readFileSync(__filename, 'utf8'));"
    ));
}

#[test]
fn bytes_that_leave_through_a_method_a_loop_or_a_pattern_are_seen() {
    assert!(reads(
        "require('fs').createReadStream(__filename).pipe(process.stdout);"
    ));
    assert!(reads(
        "let n = 0; require('fs').readFileSync(__filename).forEach(() => n++); use(n);"
    ));
    assert!(reads(
        "const s = require('fs').readFileSync(__filename, 'utf8'); for (const c of s) n++;"
    ));
    assert!(reads("const s = require('fs').readFileSync(__filename, 'utf8'); class A { static t = s.length; }"));
    assert!(reads(
        "const s = require('fs').readFileSync(__filename, 'utf8'); function f(a = s.length) {}"
    ));
    assert!(reads(
        "let n; ({ length: n } = require('fs').readFileSync(__filename, 'utf8'));"
    ));
}

#[test]
fn a_command_that_names_its_own_path_is_a_read_unless_it_runs_node_on_it() {
    assert!(reads(
        "require('child_process').spawnSync('wc', ['-c', __filename], { stdio: 'inherit' });"
    ));
    assert!(reads(
        "require('child_process').execSync('wc -c ' + __filename, { stdio: 'inherit' });"
    ));
    assert!(!reads(
        "require('child_process').fork(__filename, ['child']);"
    ));
    assert!(reads(
        "require('child_process').spawn(process.execPath, ['-e', 'x' + __filename], { stdio: 'inherit' });"
    ));
}

#[test]
fn more_forms_of_its_own_path_still_name_it() {
    assert!(reads(
        "use(require('fs').readFileSync(__filename.replace(/a/g, 'a')));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(process.argv.at(1)));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(process.argv.slice(1)[0]));"
    ));
    assert!(!reads(
        "use(require('fs').readFileSync(process.argv.slice(2)[0]));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(path.relative(process.cwd(), __filename)));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(path.resolve(__filename, '.')));"
    ));
    assert!(reads(
        "const { readFileSync: r } = require('fs'); use(r(__filename));"
    ));
    assert!(reads("use(fs.readFileSync.call(fs, __filename));"));
    assert!(reads(
        "import { URL } from 'node:url'; import { readFileSync } from 'fs'; use(readFileSync(new URL(import.meta.url)));"
    ));
    assert!(reads(
        "import process from 'node:process'; import { readFileSync } from 'fs'; use(readFileSync(process.argv[1]));"
    ));
}

#[test]
fn a_commonjs_input_that_runs_its_own_text_reads_it() {
    let alloc = Allocator::default();
    let text = "require('vm').runInThisContext(require('fs').readFileSync(__filename, 'utf8'));";
    let parsed = parse_with(&alloc, text, SourceType::script());
    assert_eq!(may_read_own_file(&parsed.program, true), OwnRead::Reads);
}

#[test]
fn a_callback_that_is_not_an_inline_function_receives_the_bytes() {
    assert!(reads(
        "require('fs').readFile(__filename, 'utf8', done); function done(e, t) { use(t); }"
    ));
    assert!(reads(
        "const done = (e, t) => use(t); require('fs').readFile(__filename, 'utf8', done);"
    ));
    assert!(reads(
        "require('fs').readFile(__filename, 'utf8', done.bind(null, 'n'));"
    ));
    assert!(reads("require('fs').readFile(__filename, 'utf8', h.done);"));
    assert!(reads(
        "require('fs').readFile(__filename, 'utf8', function () { use(arguments[1]); });"
    ));
    assert!(reads("require('fs').stat(__filename, onStat);"));
    assert!(reads(
        "require('fs').readFile(__filename, { encoding: enc }, function (e, t) {});"
    ));
    assert!(!reads(
        "require('fs').readFile(__filename, { encoding: 'utf8' }, function (e, t) {});"
    ));
}

#[test]
fn any_other_use_of_the_argument_list_may_name_its_own_path() {
    assert!(reads(
        "use(require('fs').readFileSync(process.argv.pop()));"
    ));
    assert!(reads(
        "const [, ...rest] = process.argv; use(require('fs').readFileSync(rest[0]));"
    ));
    assert!(reads(
        "for (const a of process.argv) use(require('fs').readFileSync(a));"
    ));
    assert!(reads(
        "process.argv.forEach((a) => use(require('fs').readFileSync(a)));"
    ));
    assert!(reads(
        "const a = [...process.argv]; use(require('fs').readFileSync(a[1]));"
    ));
    assert!(reads(
        "const a = process.argv; use(require('fs').readFileSync(a.find((p) => p)));"
    ));
    assert!(!reads(
        "const [node, script, ...args] = process.argv; require('fs').readFileSync(args[0]);"
    ));
    assert!(!reads(
        "if (process.argv.includes('--x')) require('fs').readFileSync(process.argv[2]);"
    ));
    assert!(!reads(
        "const args = process.argv.slice(2); args.forEach((a) => use(require('fs').readFileSync(a)));"
    ));
}

#[test]
fn a_rerun_that_passes_anything_beside_its_own_path_reads_it() {
    assert!(reads(
        "require('child_process').spawnSync(process.execPath, [__filename, __filename]);"
    ));
    assert!(reads(
        "const me = __filename; const args = [me, me]; require('child_process').spawnSync(process.execPath, args);"
    ));
    assert!(reads(
        "require('child_process').spawnSync(process.execPath, ['-p', 'x', __filename]);"
    ));
    assert!(!reads(
        "require('child_process').spawnSync(process.execPath, [__filename], { stdio: 'inherit' });"
    ));
}

#[test]
fn an_indirect_or_promisified_reader_is_a_read() {
    assert!(reads(
        "const fs = require('fs'); use((0, fs.readFileSync)(__filename, 'utf8'));"
    ));
    assert!(reads(
        "require('util').promisify(require('fs').readFile)(__filename, 'utf8').then((t) => use(t));"
    ));
}

#[test]
fn an_alias_chain_longer_than_the_rounds_counts_as_a_read() {
    let chain: String = (1..=40)
        .map(|at| format!("var v{at} = v{};", at - 1))
        .collect();
    assert!(reads(&format!(
        "var v0 = __filename; {chain} use(require('fs').readFileSync(v40));"
    )));
}

#[test]
fn a_spelled_out_script_path_may_be_its_own_file() {
    assert!(reads(
        "use(require('fs').readFileSync('/srv/app/main.js', 'utf8'));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(require('path').join(__dirname, 'main.js')));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(__dirname + '/main.cjs'));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(`${__dirname}/Main.JS`));"
    ));
    assert!(reads(
        "var p = require('path').resolve(__dirname, 'main' + '.mjs'); use(require('fs').readFileSync(p));"
    ));
    assert!(reads(
        "fetch('/static/app.js?v=3').then(r => r.text()).then(use);"
    ));
    assert!(reads(
        "fetch(new URL('./worker.js', import.meta.url)).then(r => r.text()).then(t => use(t));"
    ));
}

#[test]
fn a_spelled_out_path_of_another_kind_of_file_is_not_its_own() {
    assert!(!reads(
        "use(require('fs').readFileSync(__dirname + '/main.json'));"
    ));
    assert!(!reads(
        "use(require('fs').readFileSync(require('path').join(__dirname, 'js', 'data.txt')));"
    ));
    assert!(!reads("use(require('fs').readFileSync(__dirname + '/'));"));
    assert!(!reads(
        "console.log('main.js'); require('fs').readFileSync('a.txt');"
    ));
    assert!(!reads(
        "require('fs').readFile(require('path').join(__dirname, '' + id + '.js'), 'utf8', (e, t) => use(t));"
    ));
    assert!(!reads(
        "use(require('fs').readFileSync(__dirname + '/' + name + '.js'));"
    ));
    assert!(!reads(
        "var f = require('path').join(__dirname, '/' + ({}[id] || id) + '.chunk.js'); require('fs').readFile(f, 'utf-8', function (e, t) { use(t); });"
    ));
    assert!(!reads(
        "use(require('fs').readFileSync(`${__dirname}/${name}.js`));"
    ));
}

#[test]
fn process_taken_as_a_value_may_reach_its_own_path() {
    assert!(reads(
        "var p = process; use(require('fs').readFileSync(p.argv[1]));"
    ));
    assert!(reads(
        "const { argv } = process; use(require('fs').readFileSync(argv[1]));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(globalThis.process.argv[1]));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(global['process'].argv[1]));"
    ));
    assert!(reads(
        "function f(q) { return q.argv[1]; } use(require('fs').readFileSync(f(process)));"
    ));
    assert!(reads(
        "var k = 'argv'; use(require('fs').readFileSync(process[k][1]));"
    ));
}

#[test]
fn process_read_only_for_members_that_name_no_file_is_not_a_read() {
    assert!(!reads(
        "const { env } = process; if (typeof process !== 'undefined' && process.env.X) require('fs').readFileSync('a.txt');"
    ));
    assert!(!reads(
        "process.stdout.write(String(require('fs').readFileSync('a.txt')));"
    ));
    assert!(!reads(
        "var p = typeof process !== 'undefined' && process; var k = p[key()]; fetch('/api/x').then(use);"
    ));
    assert!(!reads(
        "var p = typeof process !== 'undefined' && process; var k = p[key()]; /x/.exec(k); win.open(k); spawn(k);"
    ));
    assert!(!reads(
        "var p = typeof process !== 'undefined' && process; import('./chunk.js').then(use); spawn(p);"
    ));
    assert!(reads(
        "import { spawnSync } from 'node:child_process'; var p = process; spawnSync('wc', [p.argv[1]]);"
    ));
    assert!(!reads(
        "process.exitCode = 1; process['env'].X = '1'; use(require('fs').readFileSync('a.txt'));"
    ));
    assert!(!reads(
        "var process = { argv: [] }; var p = process; require('fs').readFileSync(p.argv[1]);"
    ));
    assert!(!reads("use(process); require('fs');"));
}

#[test]
fn a_file_name_spelled_after_a_separator_piece_is_its_own() {
    assert!(reads(
        "console.log(require('fs').readFileSync(__dirname + '/' + 'a02.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "console.log(require('fs').readFileSync('./' + 'b01.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "console.log(require('fs').readFileSync(process.cwd() + '/' + 'b02.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "console.log(require('fs').readFileSync(`${__dirname}/${'b03.cjs'}`, 'utf8').length);"
    ));
    assert!(reads(
        "var d = __dirname; console.log(require('fs').readFileSync(d + '/' + 'b12.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "console.log(require('fs').readFileSync(module.path + '/' + 'b22.cjs').length);"
    ));
    assert!(reads(
        "console.log(require('fs').readFileSync(__dirname + '/' + 'b30.cjs' + '', 'utf8').length);"
    ));
    assert!(reads(
        "import { readFileSync } from 'node:fs'; console.log(readFileSync(import.meta.dirname + '/' + 'b18.mjs', 'utf8').length);"
    ));
}

#[test]
fn a_directory_joined_with_a_name_that_is_not_spelled_may_be_its_own() {
    assert!(reads(
        "var name = 'b13.cjs'; console.log(require('fs').readFileSync(__dirname + '/' + name, 'utf8').length);"
    ));
    assert!(reads(
        "function load(name) { return require('fs').readFileSync(__dirname + '/' + name, 'utf8'); } use(load(x));"
    ));
    assert!(reads(
        "use(require('fs').readFileSync(process.cwd() + '/' + pick()));"
    ));
}

#[test]
fn process_reached_through_its_module_may_reach_its_own_path() {
    assert!(reads(
        "import { argv } from 'node:process'; import { readFileSync } from 'node:fs'; console.log(readFileSync(argv[1], 'utf8').length);"
    ));
    assert!(reads(
        "import * as P from 'node:process'; import { readFileSync } from 'node:fs'; console.log(readFileSync(P.argv[1], 'utf8').length);"
    ));
    assert!(reads(
        "import P from 'process'; import { readFileSync } from 'node:fs'; var q = P; console.log(readFileSync(q.argv[1], 'utf8').length);"
    ));
    assert!(reads(
        "import { readFileSync } from 'node:fs'; import { argv as a } from 'process'; console.log(readFileSync(a[1], 'utf8').length);"
    ));
    assert!(reads(
        "import fs from 'node:fs'; const { argv } = await import('node:process'); console.log(fs.readFileSync(argv[1], 'utf8').length);"
    ));
    assert!(reads(
        "console.log(require('fs').readFileSync(require('process').argv[1], 'utf8').length);"
    ));
    assert!(reads(
        "const { argv } = require('node:process'); console.log(require('fs').readFileSync(argv[1], 'utf8').length);"
    ));
}

#[test]
fn a_spelled_path_read_with_a_callback_or_an_aliased_reader_is_seen() {
    assert!(reads(
        "var fs = require('fs'); fs.readFile('./c04.cjs', 'utf8', (e, d) => { console.log(d.length); });"
    ));
    assert!(reads(
        "var fs = require('fs'); fs.readFile('b20.cjs', function (e, d) { console.log(d.length); });"
    ));
    assert!(reads(
        "var fs = require('fs'); fs.stat('./c05.cjs', (e, s) => { console.log(s.size); });"
    ));
    assert!(reads(
        "var read = require('fs').readFileSync; console.log(read('./b05.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "const { readFileSync: r } = require('fs'); console.log(r('./b06.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "import { readFileSync as r } from 'node:fs'; console.log(r('./m07.mjs', 'utf8').length);"
    ));
    assert!(!reads(
        "var fs = require('fs'); fs.readFile('./c04.json', 'utf8', (e, d) => { console.log(d.length); });"
    ));
}

#[test]
fn a_call_named_like_a_read_on_a_value_that_is_no_module_is_not_a_read() {
    assert!(!reads(
        "(function (root, factory) { if (typeof exports === 'object' && typeof require === 'function') { module.exports = factory(); } else { root.Lib = factory(); } })(this, function () { var env = typeof process !== 'undefined' ? process : {}; var m = /a(b)/.exec('xab'); return { env: env, m: m }; });"
    ));
    assert!(!reads(
        "var isNode = typeof process === 'object' && process; var req = typeof require === 'function' ? require : null; console.log(/x/.exec('x'), isNode && 1, req && 1);"
    ));
    assert!(!reads(
        "var proc = typeof process !== 'undefined' ? process : undefined; var isNode = proc && proc.versions && proc.versions.node; if (isNode) { var cp = require('child_process'); } console.log(/a/.exec('a')[0], !!isNode);"
    ));
    assert!(!reads("console.log(/(\\w+)\\.js/.exec('app.js')[1]);"));
    assert!(!reads(
        "var p = typeof process !== 'undefined' && process; var t = require('x'); window.open('a.js'); use(p, t);"
    ));
    assert!(reads(
        "var p = process; var t = require('x'); thing.exec('a.js'); use(p, t);"
    ));
}

#[test]
fn process_fields_spelled_another_way_still_name_its_own_path() {
    let fs = "var fs = require('fs'); function rd(a) { console.log(fs.readFileSync(a[1], 'utf8').length); }";
    for call in [
        "rd(process['argv']);",
        "rd(process?.argv);",
        "rd(process . argv);",
        "rd(globalThis['process'].argv);",
        "rd(globalThis.process?.argv);",
        "const { process: q } = globalThis; rd(q.argv);",
    ] {
        assert!(reads(&format!("{fs} {call}")), "{call}");
    }
    assert!(reads(
        "var fs = require('fs'); console.log(fs.readFileSync(process?.argv[1], 'utf8').length);"
    ));
}

#[test]
fn other_spelled_forms_of_a_script_path_are_followed() {
    assert!(reads(
        "var fs = require('fs'); console.log(fs.readFileSync(''.concat(__dirname, '/b27.cjs')).length);"
    ));
    assert!(reads(
        "var fs = require('fs'); console.log(fs.readFileSync([__dirname, 'b04.cjs'].join('/'), 'utf8').length);"
    ));
    assert!(reads(
        "var fs = require('fs'), path = require('path'); console.log(fs.readFileSync(path.format({ dir: __dirname, base: 'b26.cjs' })).length);"
    ));
    assert!(reads(
        "var fs = require('fs'); console.log(fs.readFileSync(__dirname + require('path').sep + 'a22.cjs', 'utf8').length);"
    ));
    assert!(reads(
        "var fs = require('fs'); console.log(fs.readFileSync(Buffer.from('./a17.cjs'), 'utf8').length);"
    ));
    assert!(!reads(
        "var fs = require('fs'); console.log(fs.readFileSync([__dirname, 'b04.json'].join('/'), 'utf8').length);"
    ));
}

#[test]
fn process_as_a_value_with_a_file_module_that_is_not_proven_still_reads() {
    for body in [
        "var __importDefault = function (m) { return m && m.__esModule ? m : { default: m }; }; const fs_1 = __importDefault(require('fs')); const { argv } = process; console.log(fs_1.default.readFileSync(argv[1], 'utf8').length);",
        "import { createRequire } from 'module'; var p = process; const rq = createRequire(p.cwd() + '/'); console.log(rq('fs').readFileSync(p.argv[1], 'utf8').length);",
        "const fs = require('fs-extra'); const { argv } = process; console.log(fs.readFileSync(argv[1], 'utf8').length);",
        "function run(fs, p) { return fs.readFileSync(p.argv[1], 'utf8').length; } console.log(run(require('fs'), process));",
        "const lib = { fs: require('fs') }; var p = process; console.log(lib.fs.readFileSync(p.argv[1], 'utf8').length);",
        "var fs = [require('fs')][0]; var p = process; console.log(fs.readFileSync(p.argv[1], 'utf8').length);",
        "import('fs').then(function (fs) { var p = process; console.log(fs.readFileSync(p.argv[1], 'utf8').length); });",
    ] {
        assert!(reads(body), "{body}");
    }
}

#[test]
fn process_as_a_value_with_a_reader_under_another_name_still_reads() {
    for body in [
        "import { readFileSync as r } from 'node:fs'; const { argv } = process; console.log(r(argv[1], 'utf8').length);",
        "const { readFileSync: r } = require('fs'); const { argv } = process; console.log(r(argv[1], 'utf8').length);",
        "var read = require('fs').readFileSync; const { argv } = process; console.log(read(argv[1], 'utf8').length);",
        "var { execSync: run } = require('child_process'); const { argv } = process; console.log(run('wc -c < ' + argv[1]).toString());",
        "var cp = { run: require('child_process').execSync }; var p = process; console.log(cp.run('wc -c < ' + p.argv[1]).toString().trim());",
        "var p = process; var fs = module.constructor._load('fs'); console.log(fs.readFileSync(p.argv[1], 'utf8').length);",
    ] {
        assert!(reads(body), "{body}");
    }
}

#[test]
fn a_local_named_like_a_browser_global_is_no_global_object() {
    for body in [
        "var self = require('fs'); console.log(self.readFileSync(__filename, 'utf8').length);",
        "function load(global) { return global.readFileSync('./s02.cjs', 'utf8').length; } console.log(load(require('fs')));",
        "var document = require('fs'); console.log(document.readFileSync(__dirname + '/s04.cjs', 'utf8').length);",
        "var fs = require('fs'); console.log(({ readFileSync: fs.readFileSync }).readFileSync(__filename, 'utf8').length);",
        "var window = require('fs'); var p = process; var t = require('x'); console.log(window.readFileSync(p.argv[1], 'utf8').length, t);",
    ] {
        assert!(reads(body), "{body}");
    }
    assert!(!reads(
        "var p = typeof process !== 'undefined' && process; var t = require('x'); window.open('a.js'); self.open('b.js'); use(p, t);"
    ));
}

#[test]
fn the_content_of_a_spelled_read_kept_in_a_variable_is_a_read() {
    for body in [
        "var fs = require('fs'); var d = fs.readFileSync('./w01.cjs', 'utf8'); console.log(d.length);",
        "var fs = require('fs'); const src = fs.readFileSync('w03.cjs'); console.log(src.length);",
        "var fs = require('fs'); var d; d = fs.readFileSync('./w05.cjs', 'utf8'); console.log(d.length);",
        "var fs = require('fs'); (async () => { var d = await fs.promises.readFile('./r09.cjs', 'utf8'); console.log(d.length); })();",
        "var fs = require('fs'); var s = fs.createReadStream('./r10.cjs'); var n = 0; s.on('data', (c) => { n += c.length; }); s.on('end', () => console.log(n));",
    ] {
        assert!(reads(body), "{body}");
    }
    assert!(!reads(
        "var fs = require('fs'); var d = fs.readFileSync('./w01.json', 'utf8'); console.log(d.length);"
    ));
}

#[test]
fn a_reader_bound_promisified_or_assigned_under_another_name_is_a_read() {
    for body in [
        "var fs = require('fs'); var read = fs.readFileSync.bind(fs); console.log(read('./r01.cjs', 'utf8').length);",
        "var rf = require('util').promisify(require('fs').readFile); rf('./r02.cjs', 'utf8').then(function (d) { console.log(d.length); });",
        "var fs = require('fs'); var read; read = fs.readFileSync; console.log(read('./r04.cjs', 'utf8').length);",
        "var fs = require('fs'); var read = fs.readFileSync, r2 = read; console.log(r2('./r08.cjs', 'utf8').length);",
        "import fs, { readFileSync as r } from 'node:fs'; const q = r; console.log(q('./r11.mjs', 'utf8').length);",
        "var fs = require('fs'); var u = { read: fs.readFileSync }; console.log(u.read('./r03.cjs', 'utf8').length);",
        "var cp = require('child_process'); var run = cp.execSync; console.log(run('wc -c < r13.cjs').toString().trim());",
    ] {
        assert!(reads(body), "{body}");
    }
}

#[test]
fn more_joined_forms_of_a_script_path_are_followed() {
    assert!(reads(
        "var fs = require('fs'); console.log(fs.readFileSync(__dirname.concat('/v01.cjs'), 'utf8').length);"
    ));
    assert!(reads(
        "var fs = require('fs'), path = require('path'); console.log(fs.readFileSync([__dirname, 'v02.cjs'].join(path.sep), 'utf8').length);"
    ));
}

#[test]
fn process_from_a_module_promise_or_an_assigned_pattern_may_reach_its_own_path() {
    assert!(reads(
        "var fs = require('fs'); import('process').then((P) => console.log(fs.readFileSync(P.argv[1], 'utf8').length));"
    ));
    assert!(reads(
        "var fs = require('fs'); var q; ({ process: q } = globalThis); console.log(fs.readFileSync(q.argv[1], 'utf8').length);"
    ));
}

#[test]
fn the_recheck_keeps_what_the_input_spelled() {
    let input = "const fs = require('fs-extra'); const { argv } = process; console.log(fs.readFileSync(argv[1], 'utf8').length); // see lib/util.js";
    let output = "const fs = require('fs-extra');\nconst { argv } = process;\nconsole.log(fs.readFileSync(argv[1], 'utf8').length);\n";
    assert!(output_may_read_own_file(
        output,
        false,
        Recheck::new(false, input)
    ));
    let kept = "const fs = require('fs-extra'); var note = 'see lib/util.js'; const { argv } = process; console.log(fs.readFileSync(argv[1], 'utf8').length);";
    assert!(output_may_read_own_file(
        output,
        false,
        Recheck::new(false, kept)
    ));
}
