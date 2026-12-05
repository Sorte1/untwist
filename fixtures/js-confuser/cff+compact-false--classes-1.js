function __p_qu5X_cff_hash(int) {
  var a = (int | 0) ^ 0x9e3779b9,
    b = 0x243f6a88 | 0,
    k = 0x6a09e667 | 0;
  for (var i = 0; i < 19; i++) {
    a = a + (b << 7 ^ b >>> 3) + k | 0;
    a = a ^ a >>> 15 | 0;
    a = a + (a << 11) | 0;
    b = b ^ (a << 4) + (a >>> 9) + k | 0;
    b = b + (b << 6) | 0;
    b = b ^ b >>> 13 | 0;
    k = k + 0x7f4a7c15 | 0;
  }
  a = a ^ b | 0;
  a = a + (a << 3) | 0;
  a = a ^ a >>> 11 | 0;
  a = a + (a << 15) | 0;
  b = b ^ b >>> 13 | 0;
  b = b + (b << 7) | 0;
  b = b ^ b >>> 17 | 0;
  return (a >>> 0) * 0x100000 + (b >>> 12);
}
var __p_a1km_cff_sequence = [-218, 458, 798, 466, 527, -146, 328, 719, -913, -457, 434, 421, -683, -72, 948, -634, 107, -116, 977, 870, -508, -389, 249, 661, 155, 758, -418, -308, 879, 261, -397, -530, -784, -636, 975, 117, -826, -518, -830, -450, -119, 751, -735, -896, 674, -215, 810, -500, -824, 830, 81, 107, 306, 501, 655, -948, 428, 522, -639, -904, -330, 602, 70, 450, 941, -436, 541, -769, 437, -600, 495, 880, -704, 87, -932, -669, 546, 847, -236, 175, -112, -927, -93, -316, -785, 308, 402, -142, -160, 363, 857, -21, 26, 258, 820, -980, -791, -938, -164, -557, 916, -167, -282, 692],
  __p_rdCY_strings = "8ol?=U}FdE+ckI<b8[w!~P(nLvuqNILa}S#ZM@J@4M[GCUa*S;`hKE8=7L!)fh^rrB)p%L? D-m1QNW$Bx 0<2^BSL@`(x YmX*[c4\\Ya8:V[n%P&I[K|-,88BuLN}5;u07UBw)#H`eyr#D&_kW 1KM0}ue9-b}UzygQuUp^O6IEr O=='~j\"_{(&D,u*aK5W8riPZ]QG%SsW:o.O(q7EvfQ_O]sK+mbm[\\1x2MJ7-oEH9}Ep*84~8p~==*`AN6(/F]7XP7fQF<ZjoZ>E(n1>3GHlZMV]R4LC4b!,?bG7-$.[#N,/w>  )Ketv@o?y}E5!]|oI=Z|fPL5=o:`pU28oMJU;v] h;6*:Le<uHwMyZI$\\L4F,A^HlN_Nx:(l0r;";
function __p_LVwd_cff_xor(key, start, length) {
  for (var result = '', i = 0; i < length; i++) {
    key = key + 0x9e3779b9 | 0;
    var ks = ((key ^ key >>> 13) % 95 + 95) % 95;
    var normalized = __p_rdCY_strings["charCodeAt"](start + i) - 32;
    var shifted = ((normalized - ks) % 95 + 95) % 95;
    result += String.fromCharCode(shifted + 32);
  }
  return result;
}
function __p_gMSk_cff_sum(array) {
  for (var sum = 0, i = 0; i < array["length"]; i++) {
    sum += array[i];
  }
  return sum;
}
function __p_CyY2_cff_slice(min, max) {
  return __p_a1km_cff_sequence["slice"](min, max);
}
function __p_Mi9T_1_main(__p_Mi9T_1_states, __p_Mi9T_1_scope = {
  ["K2ytJQP"]: {}
}, __p_Mi9T_1_runtime) {
  while (__p_gMSk_cff_sum(__p_Mi9T_1_states) !== 833) {
    switch (__p_gMSk_cff_sum(__p_Mi9T_1_states)) {
      case __p_Mi9T_1_states[69] - 681:
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[15] - -1824, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[43] - 111, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[78] - -1447, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[31] - -78, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[8] - -2401, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[74] - 72, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[38] - -288, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[84] - 552, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[24] - -846, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[3] - -11, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[74] - -853;
        break;
      case 462:
        __p_Mi9T_1_scope[__p_LVwd_cff_xor(__p_Mi9T_1_states[29] + 326089, 0, 7)][__p_LVwd_cff_xor(__p_Mi9T_1_states[41] + 101827, 10, 7)] = class Animal {
          constructor(name, legs) {
            this["name"] = name;
            this["legs"] = legs;
          }
          ["describe"]() {
            return this["name"] + " walks on " + this["legs"] + " legs";
          }
          static ["compare"](left, right) {
            return left["legs"] - right["legs"];
          }
          get ["kind"]() {
            return "animal";
          }
        };
        __p_Mi9T_1_scope[__p_LVwd_cff_xor(__p_Mi9T_1_states[69] + 421281, 24, 7)][__p_LVwd_cff_xor(__p_Mi9T_1_states[35] + 129022, 34, 7)] = class Bird extends __p_Mi9T_1_scope["K2ytJQP"]["obguwuU"] {
          constructor(name) {
            super(name, 2);
            this["wings"] = 2;
          }
          ["describe"]() {
            return super["describe"]() + " and flies with " + this["wings"] + " wings";
          }
          get ["kind"]() {
            return "bird";
          }
        };
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[64] - 1389, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[59] - -2711, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[43] - 722, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[8] - 41, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[18] - 920, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[2] - -784, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[23] - 1549, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[5] - -373, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[2] - 331, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[57] - 608, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[32] - -767;
        break;
      case -197:
        if (!(__p_Mi9T_1_states[62] != -107)) {
          __p_Mi9T_1_states[5] += __p_Mi9T_1_states[38] - -2012, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[29] - -1703, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[59] - -606, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[72] - -1183, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[6] - 531, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[25] - -98, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[9] - -209, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[84] - 1561, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[66] - -882, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[36] - -617, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[23] - 26;
          break;
        }
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[20] - -2138, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[45] - 647, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[58] - -1959, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[47] - -1933, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[0] - 42, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[79] - 1930, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[45] - -855, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[46] - 3782, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[76] - -410, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[16] - 230, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[19] - 218;
        break;
      case -112:
      case __p_Mi9T_1_states[28] - 34:
      case -331:
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[65] - -1116, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[76] - 1653, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[83] - -995, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[28] - 838, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[25] - 2930, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[71] - 1968, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[69] - -1996, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[73] - -36, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[41] - 234, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[16] - 1717, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[26] - -416;
        break;
      case 990:
        __p_Mi9T_1_scope[__p_LVwd_cff_xor(__p_Mi9T_1_states[18] + 789887, 52, 7)][__p_LVwd_cff_xor(__p_Mi9T_1_states[79] + 860909, 60, 7)] = class Tally {
          [__p_LVwd_cff_xor(__p_Mi9T_1_states[72] + 556841, 72, 5)] = 0;
          ["add"](amount) {
            this["count"] += amount;
            return this;
          }
        };
        __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"] = [new __p_Mi9T_1_scope[__p_LVwd_cff_xor(__p_Mi9T_1_states[80] + 633294, 125, 7)][__p_LVwd_cff_xor(__p_Mi9T_1_states[10] + 525104, 137, 7)](__p_LVwd_cff_xor(__p_Mi9T_1_states[76] + 141886, __p_Mi9T_1_states[42] + -573, __p_Mi9T_1_states[17] + 119), __p_Mi9T_1_states[67] + 773), new __p_Mi9T_1_scope[__p_LVwd_cff_xor(__p_Mi9T_1_states[53] + 57665, 149, 7)][__p_LVwd_cff_xor(__p_Mi9T_1_states[75] + 968675, 162, 7)](__p_LVwd_cff_xor(__p_Mi9T_1_states[__p_Mi9T_1_states[48] + 830] + 319809, 111, 4)), new __p_Mi9T_1_scope[__p_LVwd_cff_xor(__p_Mi9T_1_states[48] + 235284, 169, 7)][__p_LVwd_cff_xor(__p_Mi9T_1_states[77] + 890312, 181, 7)](__p_LVwd_cff_xor(__p_Mi9T_1_states[41] + 205985, __p_Mi9T_1_states[11] + -304, __p_Mi9T_1_states[1] + -453), __p_Mi9T_1_states[47] + 500)];
        __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"][__p_LVwd_cff_xor(__p_Mi9T_1_states[53] + 382556, 193, 4)](__p_Mi9T_1_scope["K2ytJQP"]["obguwuU"][__p_LVwd_cff_xor(__p_Mi9T_1_states[32] + 901081, 205, 7)]);
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[68] - 305, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[65] - -368, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[22] - 907, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[1] - 134, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[49] - 883, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[13] - 1195, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[37] - -1029, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[63] - 848, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[2] - 544, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[59] - -1844, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[65] - 873;
        break;
      case -251:
      case __p_Mi9T_1_states[70] - 148:
      case 814:
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[68] - -1125, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[67] - -778, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[82] - -1922, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[32] - -325, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[5] - -1036, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[21] - 4867, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[49] - 946, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[4] - 1016, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[45] - -74, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[12] - -1824, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[46] - 491;
        break;
      case __p_Mi9T_1_states[38] - -834:
      case -233:
        for (const creature of __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"]) {
          console[__p_LVwd_cff_xor(__p_Mi9T_1_states[29] + 308792, 217, 3)](creature[__p_LVwd_cff_xor(__p_Mi9T_1_states[76] + 360690, 221, 8)](), creature[__p_LVwd_cff_xor(__p_Mi9T_1_states[67] + 324698, 232, 4)]);
        }
        console[__p_LVwd_cff_xor(__p_Mi9T_1_states[40] + 210032, 240, 3)](__p_LVwd_cff_xor(__p_Mi9T_1_states[7] + 829645, 250, 7), __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"][1] instanceof __p_Mi9T_1_scope["K2ytJQP"]["F8wiISX"], __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"][1] instanceof __p_Mi9T_1_scope["K2ytJQP"]["obguwuU"]);
        return console[__p_LVwd_cff_xor(__p_Mi9T_1_states[26] + 853677, 262, 3)](__p_LVwd_cff_xor(__p_Mi9T_1_states[68] + 94399, 269, 5), new __p_Mi9T_1_scope["K2ytJQP"]["afoQeBJ"]()[__p_LVwd_cff_xor(__p_Mi9T_1_states[71] + 875702, 281, 3)](__p_Mi9T_1_states[1] + -455)[__p_LVwd_cff_xor(__p_Mi9T_1_states[3] + 848056, 289, 3)](__p_Mi9T_1_states[35] + -113)[__p_LVwd_cff_xor(__p_Mi9T_1_states[59] + 388885, 292, 5)]);
        if (__p_Mi9T_1_states[__p_Mi9T_1_states[4] + -508] < 870) {
;
          break;
        }
        if (__p_Mi9T_1_states[76] != __p_Mi9T_1_states[66] + 5) {
          __p_Mi9T_1_states[5] += __p_Mi9T_1_states[52] - -10, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[36] - 913, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[3] - -1204, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[4] - -103, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[64] - 945, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[44] - 989, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[80] - -489, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[67] - -541, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[25] - 2068, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[39] - 204, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[55] - -2274;
          break;
        }
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[13] - -410, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[31] - 389, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[39] - -2551, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[35] - 932, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[66] - -1011, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[52] - 643, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[1] - 735, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[43] - 192, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[1] - 524, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[58] - -1005, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[80] - -282;
        break;
      case 688:
      case __p_Mi9T_1_states[56] - 373:
      case 115:
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[43] - -914, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[62] - -1117, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[14] - 636, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[63] - 306, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[41] - 1258, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[24] - -1314, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[64] - 2119, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[48] - 1300, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[22] - 704, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[48] - -800, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[48] - -2243;
        break;
      case -287:
      case -149:
      case 331:
        for (const creature of __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"]) {
          console[__p_LVwd_cff_xor(__p_Mi9T_1_states[82] + 963621, 301, 3)](creature[__p_LVwd_cff_xor(__p_Mi9T_1_states[32] + 175076, 306, 8)](), creature[__p_LVwd_cff_xor(__p_Mi9T_1_states[24] + 430594, 317, 4)]);
        }
        console[__p_LVwd_cff_xor(__p_Mi9T_1_states[79] + 776312, 326, 3)](__p_LVwd_cff_xor(__p_Mi9T_1_states[64] + 46387, 330, 7), __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"][1] instanceof __p_Mi9T_1_scope["K2ytJQP"]["F8wiISX"], __p_Mi9T_1_scope["K2ytJQP"]["C2xqA0n"][__p_Mi9T_1_states[49] + -829] instanceof __p_Mi9T_1_scope["K2ytJQP"]["obguwuU"]);
        return console[__p_LVwd_cff_xor(__p_Mi9T_1_states[9] + 585685, 344, 3)](__p_LVwd_cff_xor(__p_Mi9T_1_states[81] + 962929, 353, 5), new __p_Mi9T_1_scope["K2ytJQP"]["afoQeBJ"]()[__p_LVwd_cff_xor(__p_Mi9T_1_states[67] + 968878, 360, 3)](3)[__p_LVwd_cff_xor(__p_Mi9T_1_states[58] + 448598, 370, 3)](__p_Mi9T_1_states[66] + -537)[__p_LVwd_cff_xor(__p_Mi9T_1_states[64] + 491624, 378, 5)]);
        if (__p_Mi9T_1_states[19] < __p_Mi9T_1_states[18] + -107) {
          __p_Mi9T_1_states[5] += __p_Mi9T_1_states[60] - -611, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[9] - -1316, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[27] - 863, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[32] - -207, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[19] - 946, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[36] - -25, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[28] - 1034, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[82] - 533, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[49] - -746, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[6] - 34, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[8] - -982;
          break;
        }
        if (__p_Mi9T_1_states[__p_Mi9T_1_states[72] + 780] != 546) {
          __p_Mi9T_1_states[5] += __p_Mi9T_1_states[15] - -1231, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[57] - 1402, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[47] - -999, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[40] - -172, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[68] - 517, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[11] - 1537, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[2] - 576, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[79] - 1029, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[47] - -1355, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[70] - 587, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[14] - -447;
          break;
        }
        __p_Mi9T_1_states[5] += __p_Mi9T_1_states[25] - 229, __p_Mi9T_1_states[22] += __p_Mi9T_1_states[46] - 870, __p_Mi9T_1_states[25] += __p_Mi9T_1_states[82] - -827, __p_Mi9T_1_states[29] += __p_Mi9T_1_states[59] - 488, __p_Mi9T_1_states[39] += __p_Mi9T_1_states[62] - -1406, __p_Mi9T_1_states[42] += __p_Mi9T_1_states[13] - 1066, __p_Mi9T_1_states[50] += __p_Mi9T_1_states[26] - 14, __p_Mi9T_1_states[69] += __p_Mi9T_1_states[30] - 1317, __p_Mi9T_1_states[70] += __p_Mi9T_1_states[44] - -836, __p_Mi9T_1_states[71] += __p_Mi9T_1_states[1] - -202, __p_Mi9T_1_states[83] += __p_Mi9T_1_states[81] - -1166;
        break;
    }
  }
}
__p_Mi9T_1_main([...__p_CyY2_cff_slice(0, 5), 701, ...__p_CyY2_cff_slice(6, 22), -884, ...__p_CyY2_cff_slice(23, 25), 1347, ...__p_CyY2_cff_slice(26, 29), 675, ...__p_CyY2_cff_slice(30, 39), -650, ...__p_CyY2_cff_slice(40, 42), -902, ...__p_CyY2_cff_slice(43, 50), 257, ...__p_CyY2_cff_slice(51, 69), 91, 27, -698, ...__p_CyY2_cff_slice(72, 83), 653, -785]);
