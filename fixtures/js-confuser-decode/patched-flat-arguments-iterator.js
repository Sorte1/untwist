"use strict";var n=0;var P=Object.getPrototypeOf([][Symbol.iterator]());var real=P.next;P.next=function(){n++;return real.call(this)};
function __p_A_flat_bump(){"use strict";var[__p_O_flat_object,[step]]=arguments;return __p_O_flat_object["s1"]+step}
var total=1;
function bump(...__p_a_args){var __p_O_flat_object={get"s1"(){return total}};return __p_A_flat_bump(__p_O_flat_object,__p_a_args)}
var b=n;console.log(bump(4),n-b);
