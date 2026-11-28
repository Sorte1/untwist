"use strict";function __p_A_flat_bump(){"use strict";var[__p_O_flat_object,[a]]=arguments;return typeof a;function a(){}}
var total=0;function show(v){return "["+v+"]"}
function bump(...__p_a_args){var __p_O_flat_object={get"s1"(){return total},set"s1"(__p_v_value){total=__p_v_value},get"t1"(){return typeof total},"c1"(...args){return show(...args)}};return __p_A_flat_bump(__p_O_flat_object,__p_a_args)}
console.log(bump(1));