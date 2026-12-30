use untwist::{Options, Pipeline};

pub const ROTATOR: &str = "(function(a,b){var c=L,d=a();while(!![]){try{var e=parseInt(c(0))/1+parseInt(c(1))/2;if(e===b)break;else d['push'](d['shift']());}catch(f){d['push'](d['shift']());}}}(A,6));\n";
pub const ARRAY: &str =
    "function A(){var u=['2x','8y','zz'];A=function(){return u;};return A();}\n";
pub const END: &str = "console.log('end');\n";
pub const LOG: &str = "console.log('in decoder');";

fn decoder(effect: &str) -> String {
    format!("function L(a,b){{{effect}a=a-0;var c=A();var d=c[a];return d;}}\n")
}

pub fn unit(effect: &str) -> String {
    format!("{ROTATOR}{}{ARRAY}", decoder(effect))
}

pub fn second_unit(effect: &str) -> String {
    unit(effect)
        .replace("c=L", "c=M")
        .replace("function L(", "function M(")
        .replace("(A,6)", "(B,6)")
        .replace("A()", "B()")
        .replace("A=", "B=")
}

pub fn effect_rows() -> Vec<(String, String)> {
    let rows: [(&str, String); 16] = [
        ("log", format!("{}{END}", unit(LOG))),
        ("exit code", format!("{}{END}", unit("process.exitCode=3;"))),
        (
            "counter",
            format!("var hits=0;\n{}console.log('end',hits);\n", unit("hits++;")),
        ),
        (
            "property",
            format!("var o={{}};\n{}console.log('end',o.k);\n", unit("o.k=a;")),
        ),
        (
            "default parameter",
            format!("{ROTATOR}function L(a,b=console.log('p')){{a=a-0;var c=A();return c[a];}}\n{ARRAY}{END}"),
        ),
        (
            "call in a dead branch",
            format!("{}if(false){{console.log(L(0));}}\n{END}", unit(LOG)),
        ),
        ("dead alias", format!("{}var z=L;\n{END}", unit(LOG))),
        (
            "in a wrapper",
            format!("(function(){{{}{END}}})();\n", unit(LOG)),
        ),
        (
            "in a function called twice",
            format!("function f(){{{}return 1}}\nf();f();{END}", unit(LOG)),
        ),
        (
            "second unit",
            format!("{}{}{END}", unit(""), second_unit(LOG)),
        ),
        (
            "parseInt replaced before",
            format!("parseInt=function(x){{console.log('pi',x);return +x[0];}};\n{}{END}", unit("")),
        ),
        (
            "parseInt replaced before a nested unit",
            format!("parseInt=function(x){{console.log('pi',x);return +x[0];}};\nfunction f(){{{}return 1}}\nf();{END}", unit("")),
        ),
        (
            "shift replaced through an alias",
            format!("var p=Array.prototype,s=p.shift;p.shift=function(){{console.log('shift');return s.call(this);}};\n(function(){{{}{END}}})();\n", unit("").replace(",6)", ",5)").replace("'2x','8y','zz'", "'8y','zz','1x'")),
        ),
        (
            "index setter",
            format!("Object.defineProperty(Array.prototype,'1',{{set(v){{console.log('set',v);Object.defineProperty(this,'1',{{value:v,writable:true,configurable:true,enumerable:true}});}},configurable:true}});\n(function(){{{}{END}}})();\n", unit("").replace(",6)", ",5)").replace("'2x','8y','zz'", "'8y','1x'")),
        ),
        (
            "log before",
            format!("console.log('start');\n{}{END}", unit(LOG)),
        ),
        ("used", format!("{}console.log(L(2));\n", unit(LOG))),
    ];
    rows.into_iter()
        .map(|(label, source)| (label.to_string(), source))
        .collect()
}

pub fn endless_rows() -> [(&'static str, String); 4] {
    [
        (
            "checksum never reached",
            format!("{}{END}", unit("").replace("(A,6)", "(A,7)")),
        ),
        (
            "write to a const",
            format!("const o={{a:1}};\n{}{END}", unit("if(a==1){o=2}")),
        ),
        (
            "write to the array",
            format!("{ROTATOR}function L(a,b){{a=a-0;let c=A();[c]=[9];var d=c[a];return d;}}\n{ARRAY}{END}"),
        ),
        (
            "decoder set after the rotator",
            format!("{ROTATOR}var L=function(a){{a=a-0;var c=A();return c[a];}};\n{ARRAY}{END}"),
        ),
    ]
}

pub const NEEDS_THE_BUILT_IN_PREMISE: [&str; 4] = [
    "parseInt replaced before",
    "parseInt replaced before a nested unit",
    "shift replaced through an alias",
    "index setter",
];

pub fn builtin_effect_rows() -> Vec<(String, String)> {
    let effects = [
        ("Math", "Math.zed=1;", "Math.zed"),
        ("Math on one call", "if(a==1)Math.zed=1;", "Math.zed"),
        ("prototype", "String.prototype.zed=1;", "''.zed"),
        ("this", "this.zed=1;", "globalThis.zed"),
        ("code text", "Function('zed=5')();", "globalThis.zed"),
        (
            "assign",
            "Object.assign(Object.prototype,{zed:1});",
            "({}).zed",
        ),
        (
            "after a long loop",
            "for(var i=0;i<1e6;i++);Math.zed=1;",
            "Math.zed",
        ),
        ("freeze", "Object.freeze(Math);", "Object.isFrozen(Math)"),
    ];
    let skipped_term = unit("if(c[a]=='qq'&&a==1)Function('zed=5')();return c[a];")
        .replace("{if(", "{a=a-0;var c=A();if(")
        .replace("'2x','8y','zz'", "'zz','qq','ww','2x','8y'");
    effects
        .into_iter()
        .map(|(label, effect, seen)| {
            let source = format!("{}console.log('end',{seen});\n", unit(effect));
            (label.to_string(), source)
        })
        .chain([(
            "code text on a call the checksum does not need".to_string(),
            format!("{skipped_term}console.log('end',globalThis.zed);\n"),
        )])
        .collect()
}

pub const SKIPPED_ARRAY: &str =
    "function A(){var u=['zz','qq','ww','2x','8y'];A=function(){return u;};return A();}\n";
const SKIPPED_EFFECTS: [(&str, &str, &str); 12] = [
    ("freeze", "Object.freeze(Math);", "Object.isFrozen(Math)"),
    (
        "define",
        "Object.defineProperty(Math,'zed',{value:1});",
        "Math.zed",
    ),
    ("assign", "Object.assign(Math,{zed:1});", "Math.zed"),
    (
        "code text that logs",
        "Function('console.log(5)')();",
        "globalThis.zed",
    ),
    ("code text", "Function('zed=1')();", "globalThis.zed"),
    (
        "new code text",
        "new Function('zed=1')();",
        "globalThis.zed",
    ),
    (
        "code text that writes a built-in",
        "Function('Math.zed=1')();",
        "Math.zed",
    ),
    (
        "code text by a function's constructor",
        "(function(){}).constructor('zed=1')();",
        "globalThis.zed",
    ),
    (
        "code text by a joined key",
        "(function(){})['constr'+'uctor']('zed=1')();",
        "globalThis.zed",
    ),
    (
        "code text by a joined key in a local",
        "var q=(function(){})['constr'+'uctor'];q('zed=1')();",
        "globalThis.zed",
    ),
    (
        "new code text by a joined key",
        "var q=(function(){})['constr'+'uctor'];var r=new q('zed=1');r();",
        "globalThis.zed",
    ),
    (
        "code text by a joined key through call",
        "var q=(function(){})['constr'+'uctor'];q['call'](0,'zed=1')['call'](0);",
        "globalThis.zed",
    ),
];

pub fn plain_decoder(effect: &str) -> String {
    format!(
        "function L(a,b){{a=a-0;var c=A();var d=c[a];if(d=='qq'&&a==1){{{effect}}}return d;}}\n"
    )
}

pub fn caching_decoder(effect: &str) -> String {
    format!("function L(a,b){{var c=A();L=function(a,b){{a=a-0;var d=c[a];if(L.init===undefined){{var f=function(s){{return s+'';}};L.dec=f;L.memo={{}};L.init=!![];}}var k=c[0];var h=a+k;var g=L.memo[h];if(!g){{if(d=='qq'&&a==1){{{effect}}}d=L.dec(d);L.memo[h]=d;}}else{{d=g;}}return d;}};return L(a,b);}}\n")
}

pub fn write_only_memo_decoder(effect: &str) -> String {
    format!("function L(a,b){{a=a-0;var c=A();var d=c[a];if(L.init===undefined){{var f=function(s){{return s+'';}};L.dec=f;L.memo={{}};L.init=!![];}}var k=c[0];if(L.first!==k){{L.spare={{}};L.first=k;}}var g=L.memo[a];if(g===undefined){{if(d=='qq'&&a==1){{{effect}}}d=L.dec(d);L.spare[a]=d;}}else{{d=g;}}return d;}}\n")
}

fn skipped_rows(decoder: fn(&str) -> String) -> Vec<(String, String)> {
    SKIPPED_EFFECTS
        .into_iter()
        .map(|(label, effect, seen)| {
            let source = format!(
                "{ROTATOR}{}{SKIPPED_ARRAY}console.log(L(2),L(4));\nconsole.log('end',{seen});\n",
                decoder(effect)
            );
            (label.to_string(), source)
        })
        .collect()
}

pub fn skipped_term_rows() -> Vec<(String, String)> {
    skipped_rows(plain_decoder)
}

pub fn skipped_miss_rows() -> Vec<(String, String)> {
    skipped_rows(caching_decoder)
}

pub fn skipped_write_only_memo_rows() -> Vec<(String, String)> {
    skipped_rows(write_only_memo_decoder)
}

fn lane(unsafe_transforms: bool, source: &str) -> String {
    let options = Options {
        unsafe_transforms,
        ..Options::default()
    };
    Pipeline::new(options).run(source).code().to_string()
}

pub fn default_lane(source: &str) -> String {
    lane(false, source)
}

pub fn unsafe_lane(source: &str) -> String {
    lane(true, source)
}

pub fn keeps_the_rotator(code: &str) -> bool {
    code.contains("shift")
}
