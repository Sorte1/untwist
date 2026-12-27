use untwist::{Options, Pipeline};

const ROTATOR: &str = "(function(a,b){var c=L,d=a();while(!![]){try{var e=parseInt(c(0))/1+parseInt(c(1))/2;if(e===b)break;else d['push'](d['shift']());}catch(f){d['push'](d['shift']());}}}(A,6));\n";
const ARRAY: &str = "function A(){var u=['2x','8y','zz'];A=function(){return u;};return A();}\n";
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

pub fn default_lane(source: &str) -> String {
    Pipeline::new(Options::default())
        .run(source)
        .code()
        .to_string()
}

pub fn keeps_the_rotator(code: &str) -> bool {
    code.contains("shift")
}
