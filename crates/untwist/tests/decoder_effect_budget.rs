use untwist::{Options, Output, Pipeline};

const UNITS: usize = 40;
const SLOW_LOOP: &str = "for(var x=0;x<2000;x++){for(var y=0;y<1000;y++){a=a+1-1;}}";
const MOST_STEPS: u64 = 40_000_000;

fn endless_units(count: usize) -> String {
    (0..count)
        .map(|unit| {
            format!(
                "(function(a,b){{var c=L{unit},d=a();while(!![]){{try{{var e=parseInt(c(0))/1+parseInt(c(1))/2;if(e===b)break;else d['push'](d['shift']());}}catch(f){{d['push'](d['shift']());}}}}}}(A{unit},7));\n\
                 function L{unit}(a,b){{a=a-0;var c=A{unit}();var d=c[a];return d;}}\n\
                 function A{unit}(){{var u=['2x','8y','zz'];A{unit}=function(){{return u;}};return A{unit}();}}\n"
            )
        })
        .collect()
}

fn unsafe_options() -> Options {
    Options {
        unsafe_transforms: true,
        ..Options::default()
    }
}

fn run(options: Options, count: usize) -> Output {
    Pipeline::new(options).run(&endless_units(count))
}

fn rotators_left(result: &Output) -> usize {
    result.code().matches("shift").count() / 2
}

fn names_the_budget(result: &Output) -> bool {
    result
        .notes
        .iter()
        .any(|note| note.message.contains("step budget for running rotators"))
}

fn assert_shares_the_budget(result: &Output) {
    let spent = result.stats.decode.steps;
    assert!(spent <= MOST_STEPS, "spent {spent} steps");
    assert!(names_the_budget(result), "{:?}", result.notes);
}

#[test]
fn rotators_that_never_end_share_one_step_budget_per_input() {
    let result = run(Options::default(), UNITS);
    assert_shares_the_budget(&result);
    assert_eq!(rotators_left(&result), UNITS);
}

#[test]
fn rotators_past_the_step_budget_are_kept_under_unsafe() {
    let result = run(unsafe_options(), UNITS);
    assert_shares_the_budget(&result);
    let left = rotators_left(&result);
    assert!(left > UNITS / 2 && left < UNITS, "{left} rotators left");
}

#[test]
fn each_input_of_a_run_has_its_own_step_budget() {
    let first = run(unsafe_options(), UNITS);
    let second = run(unsafe_options(), 1);
    assert!(names_the_budget(&first));
    assert!(!names_the_budget(&second), "{:?}", second.notes);
    assert_eq!(rotators_left(&second), 0);
}

fn long_unit(number: usize, terms: usize, (target, effort): (usize, &str)) -> String {
    let sum: Vec<String> = (0..terms)
        .map(|term| format!("parseInt(c({}))/{}", term % 3, term + 1))
        .collect();
    format!(
        "(function(a,b){{var c=L{number},d=a();while(!![]){{try{{var e={};if(e===b)break;else d['push'](d['shift']());}}catch(f){{d['push'](d['shift']());}}}}}}(A{number},{target}));\n\
         function L{number}(a,b){{a=a-0;{effort}var c=A{number}();var d=c[a];return d;}}\n\
         function A{number}(){{var u=['2x','8y','zz'];A{number}=function(){{return u;}};return A{number}();}}\n",
        sum.join("+")
    )
}

#[test]
fn a_rotator_that_needs_more_than_the_steps_left_is_kept() {
    let slow = long_unit(9, 2, (6, SLOW_LOOP));
    let endless = [long_unit(0, 4, (7, "")), long_unit(1, 4, (7, ""))].concat();
    let alone = Pipeline::new(unsafe_options()).run(&slow);
    assert_eq!(rotators_left(&alone), 0);
    let result = Pipeline::new(unsafe_options()).run(&format!("{endless}{slow}"));
    assert!(names_the_budget(&result), "{:?}", result.notes);
    assert_eq!(rotators_left(&result), 1);
}
