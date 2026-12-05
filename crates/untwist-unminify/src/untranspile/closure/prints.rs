use super::runtime::Role;

pub const CAP: u32 = 8_000;

pub struct Named {
    pub path: &'static str,
    pub hash: u128,
}

pub struct Renamed {
    pub hash: u128,
    pub role: Option<Role>,
    pub external: &'static [u128],
}

pub struct Factory {
    pub target: &'static str,
    pub hash: u128,
    pub external: &'static [u128],
}

pub const NAMED: &[Named] = &[
    Named {
        path: "ASSUME_ES2020",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "ASSUME_ES5",
        hash: 0xb8b3ffbb75e480811b3aadbf3affb422,
    },
    Named {
        path: "ASSUME_ES6",
        hash: 0xfe8c56f9a081332b2324dec91fa9c977,
    },
    Named {
        path: "ASSUME_NO_NATIVE_MAP",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "ASSUME_NO_NATIVE_SET",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "AsyncGeneratorWrapper",
        hash: 0x9fe7a04356144cd0b4045f09735aec16,
    },
    Named {
        path: "AsyncGeneratorWrapper$ActionEnum",
        hash: 0x1a778a780f7c80a56ed9d99f1bca3bb7,
    },
    Named {
        path: "AsyncGeneratorWrapper$ActionRecord",
        hash: 0x313bd427ebb820abe9d0a39d6ae66972,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionFrame_",
        hash: 0x07cf73042a1e2cfba5bf146cf70e6a5a,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionNode_",
        hash: 0x9a45de736c8e4d87f2696551510c4278,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_",
        hash: 0x25c7f9545dc6e7aa43f065ed0936d45c,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_.prototype.drop",
        hash: 0x1facbd066008cdb024a3122c3f334c93,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_.prototype.drop",
        hash: 0xd57f5fd5e4e89f34048556e5401ff2f7,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_.prototype.enqueue",
        hash: 0x189c4cd1690fbc5fadde71b0b8202cc6,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_.prototype.enqueue",
        hash: 0x880af3bf5342567f2943bebc037b6881,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_.prototype.first",
        hash: 0xb88094fa0680c73f088c921a3d84b3bb,
    },
    Named {
        path: "AsyncGeneratorWrapper$ExecutionQueue_.prototype.isEmpty",
        hash: 0x3b57490df12ad076c56546d525596d05,
    },
    Named {
        path: "AsyncGeneratorWrapper$GeneratorMethod",
        hash: 0xbd4faaabe932fadbd5e4eb34fb499d8c,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.enqueueMethod_",
        hash: 0x2b7a852db4eccf5fe669823689553a53,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.enqueueMethod_",
        hash: 0xd4ef4db614a971dae1c39ce1ef0afdf7,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.handleDelegateError_",
        hash: 0x0dc61e777683170c52ab29d14e654b50,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.handleDelegateResult_",
        hash: 0x0b6938641ff7afc16a863d2e6c4518ef,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.handleDelegateResult_",
        hash: 0x55770823ec698c38597e95b3b4bbefc2,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.next",
        hash: 0x2cb0b55a603ca7780e0ede32613ead29,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.rejectAndClose_",
        hash: 0x412c034f7daa50242eabae6d659c5998,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.rejectAndClose_",
        hash: 0xdb73c5f83f841172194b065e5c4eaa11,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.return",
        hash: 0xbb3f77fe8cc608bee8f6b332ad6b2277,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.runDelegateFrame_",
        hash: 0xbdeef8a13435ccb3035448ea6aee2511,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.runDelegateFrame_",
        hash: 0xf7676825c5b81298276cb955473eee39,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.runFrame_",
        hash: 0x5a824f3decbf5e1f65686888c801305e,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.runFrame_",
        hash: 0x9257f0b70718d78bed9b03bb0f7a347a,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.runGeneratorFrame_",
        hash: 0xd45276f8854c4dd32e7f4944bc64ad4a,
    },
    Named {
        path: "AsyncGeneratorWrapper.prototype.throw",
        hash: 0xd2db67c4d2cd30937d478303ed09af7b,
    },
    Named {
        path: "AsyncIteratorFromSyncWrapper",
        hash: 0xbb8fbe36b3462c65558a43559e4bbc77,
    },
    Named {
        path: "AsyncIteratorFromSyncWrapper",
        hash: 0xf971b9227f3a10b323849af9cc20dde6,
    },
    Named {
        path: "ES6_CONFORMANCE",
        hash: 0x2d40ac24ea48cb397c05a9ffa036e94a,
    },
    Named {
        path: "FORCE_POLYFILL_PROMISE",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "FORCE_POLYFILL_PROMISE_WHEN_NO_UNHANDLED_REJECTION",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "INSTRUMENT_ASYNC_CONTEXT",
        hash: 0x14b5225c1c9cd550f365a00763b23334,
    },
    Named {
        path: "ISOLATE_POLYFILLS",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "IS_SYMBOL_NATIVE",
        hash: 0x19ad2784cdf07d8e9dfb6677ab374742,
    },
    Named {
        path: "ITERATOR_STATE_COMPLETED",
        hash: 0x51b5e505c7ae66f58e7f64aa3d0d723a,
    },
    Named {
        path: "ITERATOR_STATE_EXECUTING",
        hash: 0x55764674a344e1ad2bb3e91884fe0263,
    },
    Named {
        path: "ITERATOR_STATE_SUSPENDED_START",
        hash: 0x73df6c85b64629a62cc840ec1a97c515,
    },
    Named {
        path: "ITERATOR_STATE_SUSPENDED_YIELD",
        hash: 0x256f6c86a92e8865d73cc0070ddfee79,
    },
    Named {
        path: "MapEntry",
        hash: 0xaa262600d080cffcda651e96490171d6,
    },
    Named {
        path: "POLYFILL_PREFIX",
        hash: 0xe339b7d0db630edb264f7730e2fc4fa8,
    },
    Named {
        path: "TRUST_ES6_POLYFILLS",
        hash: 0xf04a26ee3d337ce61944337ec3494a6e,
    },
    Named {
        path: "TYPED_ARRAY_CLASSES",
        hash: 0x5d0799e2e1a6d45f4af6a4d67a70ce77,
    },
    Named {
        path: "TYPED_ARRAY_CLASSES",
        hash: 0xa1955a965585dd00a490eaea490ff130,
    },
    Named {
        path: "USE_PROXY_FOR_ES6_CONFORMANCE_CHECKS",
        hash: 0x2d28501a66adef190c7f5b220994e76d,
    },
    Named {
        path: "arrayFromIterable",
        hash: 0x631d7398020e83be7e86e3c0ad08cabe,
    },
    Named {
        path: "arrayFromIterable",
        hash: 0xf7632839aa09a33b0bdeb58697dfc2dd,
    },
    Named {
        path: "arrayFromIterator",
        hash: 0x5e1a7c6d2ae2e0307f90dce93977511e,
    },
    Named {
        path: "arrayIterator",
        hash: 0x3e8841955195620975615c2d1b9c29e5,
    },
    Named {
        path: "arrayIteratorImpl",
        hash: 0x3f6a768785bdfffdf6bb0db3ac412b9d,
    },
    Named {
        path: "arrayIteratorImpl",
        hash: 0xc65dd5823123846315191eaaf149390c,
    },
    Named {
        path: "assign",
        hash: 0x79ce7161f997950f5d0816302039e496,
    },
    Named {
        path: "assign",
        hash: 0xef335ac7d40ae690a8f3a198975fb81d,
    },
    Named {
        path: "asyncExecutePromiseGenerator",
        hash: 0x236f535d20a896f767452abf29501ef8,
    },
    Named {
        path: "asyncExecutePromiseGenerator",
        hash: 0x820b1fe93d45a1937914eb5a45876526,
    },
    Named {
        path: "asyncExecutePromiseGeneratorFunction",
        hash: 0x1ed806eb16075d888159e3bcd42bbad7,
    },
    Named {
        path: "asyncExecutePromiseGeneratorProgram",
        hash: 0x50285ba7d6553e6a907aaae9e3e1a1c9,
    },
    Named {
        path: "checkEs6ConformanceViaProxy",
        hash: 0x1f772189f51248c06702c402cfb3ecaf,
    },
    Named {
        path: "checkIsObject",
        hash: 0x0e222759e38bc67ce77ab1615bff1c1b,
    },
    Named {
        path: "construct",
        hash: 0x74cbe9b15191fb96e1b358184c4ed9f3,
    },
    Named {
        path: "createLazyIterator",
        hash: 0x70490c4e5b2656e1136365cfd532a0ff,
    },
    Named {
        path: "createLazyIterator",
        hash: 0xc5d5ea132e5f788cfb6ccd0a8ed0ce9e,
    },
    Named {
        path: "createTemplateTagFirstArg",
        hash: 0x9691d7d903dd7d7b667dbbe824411f2f,
    },
    Named {
        path: "createTemplateTagFirstArgWithRaw",
        hash: 0x10973ed62143b12fe2325bf3a0e8679c,
    },
    Named {
        path: "defineProperty",
        hash: 0x336046807fca9d23965e2d68e1754321,
    },
    Named {
        path: "generator",
        hash: 0x1cac7e3cbc3218f8d1840ca529474114,
    },
    Named {
        path: "generator.Context",
        hash: 0xf71e5f7a26cd394448440935add0b112,
    },
    Named {
        path: "generator.Context.PropertyIterator",
        hash: 0x018e42dfdaf3d3189fc5eff0c9931ae3,
    },
    Named {
        path: "generator.Context.PropertyIterator.prototype.getNext",
        hash: 0x88dd654fcb252eb4784e5f025f235722,
    },
    Named {
        path: "generator.Context.PropertyIterator.prototype.getNext",
        hash: 0xebc649343e3a1b0dac97a7cbbb7e18b7,
    },
    Named {
        path: "generator.Context.PropertyIterator.prototype.getNext",
        hash: 0xedf44716d1ad5d9c2af2bddadd446ef0,
    },
    Named {
        path: "generator.Context.prototype.enterCatchBlock",
        hash: 0x56f387988ec557f5741a4f134638ed7c,
    },
    Named {
        path: "generator.Context.prototype.enterCatchBlock",
        hash: 0xc53e3e9ab392e0536fa7989fbec652e5,
    },
    Named {
        path: "generator.Context.prototype.enterFinallyBlock",
        hash: 0x92a37de3a82f9975f16c296116a1ce10,
    },
    Named {
        path: "generator.Context.prototype.enterFinallyBlock",
        hash: 0xa42192bf6955c65ec4fc9579a5997894,
    },
    Named {
        path: "generator.Context.prototype.enterFinallyBlock",
        hash: 0xb0433d85bd6918a26759d5435e292021,
    },
    Named {
        path: "generator.Context.prototype.forIn",
        hash: 0x47382e6cca91e410e8fc7feefe5e6c64,
    },
    Named {
        path: "generator.Context.prototype.forIn",
        hash: 0x8fa3b8291d9a9436dec8efeae25ce5c0,
    },
    Named {
        path: "generator.Context.prototype.getNextAddressJsc",
        hash: 0x18e31c74c77a02dc709269cf2fdc0b0f,
    },
    Named {
        path: "generator.Context.prototype.getYieldResultJsc",
        hash: 0xc7fc61ca819db867825dadfc93d16ebc,
    },
    Named {
        path: "generator.Context.prototype.jumpThroughFinallyBlocks",
        hash: 0x06dd91b0d5cb68cb609f257bd2943951,
    },
    Named {
        path: "generator.Context.prototype.jumpThroughFinallyBlocks",
        hash: 0x2518ad8e96f550c818c876ca27cf448c,
    },
    Named {
        path: "generator.Context.prototype.jumpThroughFinallyBlocks",
        hash: 0xa6f16362bcdb5c64a795175576dfe157,
    },
    Named {
        path: "generator.Context.prototype.jumpTo",
        hash: 0x393c37dafe96e10542e930f059ba70c5,
    },
    Named {
        path: "generator.Context.prototype.jumpTo",
        hash: 0x9ebba46617bb8163999efb47302b2272,
    },
    Named {
        path: "generator.Context.prototype.jumpToEnd",
        hash: 0x85d8fe7db1cf524b22ba120c569f9707,
    },
    Named {
        path: "generator.Context.prototype.jumpToEnd",
        hash: 0xfd368ee9e07c47a4bac517f4d2c4aa6a,
    },
    Named {
        path: "generator.Context.prototype.jumpToErrorHandler_",
        hash: 0x2321305b954362e61b1f944c421dd610,
    },
    Named {
        path: "generator.Context.prototype.leaveFinallyBlock",
        hash: 0x0451f83a580e7e90daaabbaf2a430dda,
    },
    Named {
        path: "generator.Context.prototype.leaveFinallyBlock",
        hash: 0xaaa82311912df41d2473a90b30dcd89e,
    },
    Named {
        path: "generator.Context.prototype.leaveFinallyBlock",
        hash: 0xf5f3e14403c3553573cc5be118c4850a,
    },
    Named {
        path: "generator.Context.prototype.leaveTryBlock",
        hash: 0x53ffebcff1d08d3d53fe1b5238892fd3,
    },
    Named {
        path: "generator.Context.prototype.leaveTryBlock",
        hash: 0xe8b13696ab0357b4874d30f1266c13df,
    },
    Named {
        path: "generator.Context.prototype.next_",
        hash: 0xe1cdb2551c5a616cf3cedbd5abf5f710,
    },
    Named {
        path: "generator.Context.prototype.return",
        hash: 0x584092c8359dc1870e30c32f35c00b84,
    },
    Named {
        path: "generator.Context.prototype.return",
        hash: 0xe1b10ffdf5e7bfddce90a6ff9eaf8d99,
    },
    Named {
        path: "generator.Context.prototype.setCatchFinallyBlocks",
        hash: 0x02fd6b71e38ba0bf72db7228b99e759c,
    },
    Named {
        path: "generator.Context.prototype.setCatchFinallyBlocks",
        hash: 0x094ff58588516fc738134def27490d4e,
    },
    Named {
        path: "generator.Context.prototype.setCatchFinallyBlocks",
        hash: 0x523652601cf662d20e2a43ad9142662c,
    },
    Named {
        path: "generator.Context.prototype.setFinallyBlock",
        hash: 0xbb39c7a19dd669520b4487c0fc4c6b14,
    },
    Named {
        path: "generator.Context.prototype.setFinallyBlock",
        hash: 0xbfa4a183c1ef93121d3612a45e97e970,
    },
    Named {
        path: "generator.Context.prototype.start_",
        hash: 0xf070fcd980c7bf00a4203edd86f897a1,
    },
    Named {
        path: "generator.Context.prototype.stop_",
        hash: 0x206c72a2ac70d01698c84bae39dc5224,
    },
    Named {
        path: "generator.Context.prototype.throw_",
        hash: 0xcd5c17ccce68f74f0141c14fe9cc3780,
    },
    Named {
        path: "generator.Context.prototype.yield",
        hash: 0xaccab6957ed939fda97203e0c90b7cc7,
    },
    Named {
        path: "generator.Context.prototype.yield",
        hash: 0xf38840ab5b9298aa12f7094f266091f4,
    },
    Named {
        path: "generator.Context.prototype.yieldAll",
        hash: 0x628108e03ee6a65450588946cddc2739,
    },
    Named {
        path: "generator.Context.prototype.yieldAll",
        hash: 0x6990a89c37a902e487209070874c441b,
    },
    Named {
        path: "generator.Engine_",
        hash: 0x86932259fac321a681bdd8076cda398a,
    },
    Named {
        path: "generator.Engine_.prototype.nextStep_",
        hash: 0x279403dd6d53d3c922d62956dbecbcf8,
    },
    Named {
        path: "generator.Engine_.prototype.nextStep_",
        hash: 0x9702db4b1d11f09a1b25c948fd07e681,
    },
    Named {
        path: "generator.Engine_.prototype.next_",
        hash: 0x9ae6b416c35af077363f449ec9b4e6ec,
    },
    Named {
        path: "generator.Engine_.prototype.return_",
        hash: 0x91aa7fb00c9c52f1edfe43675a53fc5f,
    },
    Named {
        path: "generator.Engine_.prototype.return_",
        hash: 0xc7c11e1493637edd0799b71a63762db0,
    },
    Named {
        path: "generator.Engine_.prototype.throw_",
        hash: 0x15db99ed6789b9c2f4e6b5f18bc04222,
    },
    Named {
        path: "generator.Engine_.prototype.throw_",
        hash: 0x69f0848013410ddaab74e2913cae565f,
    },
    Named {
        path: "generator.Engine_.prototype.yieldAllStep_",
        hash: 0xe41cbe3c752204e9c836a199af847bb4,
    },
    Named {
        path: "generator.Generator_",
        hash: 0x0500a013b8a72ff1fd97cf6b11581737,
    },
    Named {
        path: "generator.createGenerator",
        hash: 0x8900f901b9378e03c84cec0c673f8022,
    },
    Named {
        path: "generator.createGenerator",
        hash: 0xae16afbf71413da0a7934aae66d226c4,
    },
    Named {
        path: "generator.ensureIteratorResultIsObject_",
        hash: 0x9ca948f0810f08d3807aa6ed83fe3b01,
    },
    Named {
        path: "getConstructImplementation",
        hash: 0x0fabd636ff51de312143df9deca71807,
    },
    Named {
        path: "getConstructImplementation",
        hash: 0x3363fe4fc6bdf4e0d238f949a6d0b35d,
    },
    Named {
        path: "getGlobal",
        hash: 0x562f45b8fde8c1c33ca46c87b6e1f8e3,
    },
    Named {
        path: "getGlobal",
        hash: 0x776ebcc2b19da566c4d60903be821648,
    },
    Named {
        path: "getIteratorPrototype",
        hash: 0xf2c5ad4b73c1af69d2058db2a718aeae,
    },
    Named {
        path: "getIteratorPrototype",
        hash: 0xf5800362bb676569820250a076b227ee,
    },
    Named {
        path: "getLazyIteratorState",
        hash: 0xe4eb179d4e08d40ada6f35048b2df047,
    },
    Named {
        path: "getRestArguments",
        hash: 0x29550eed8d5f464fac28ace7f3be9a8b,
    },
    Named {
        path: "getRestArguments",
        hash: 0xb2104704871ce83a9707625fb2cf025b,
    },
    Named {
        path: "global",
        hash: 0xb82df586b5356eab8ee4779a8195aa00,
    },
    Named {
        path: "inherits",
        hash: 0x21865417f242e044007d2697b397ba63,
    },
    Named {
        path: "inherits",
        hash: 0xd52a4e2da98be062d5f095888a21b809,
    },
    Named {
        path: "initSymbol",
        hash: 0xaa262600d080cffcda651e96490171d6,
    },
    Named {
        path: "iteratorClose",
        hash: 0xa1651a127b2afeaadc6d0c002eecfbcd,
    },
    Named {
        path: "iteratorClose",
        hash: 0xfa878da13410bd442ce83c3d61e309a4,
    },
    Named {
        path: "iteratorCloseAbrupt",
        hash: 0x98257d43f7b15244fa07e8c46ad79f5f,
    },
    Named {
        path: "iteratorCloseAbrupt",
        hash: 0xeba83c86a7cd9e464fab5fb8962a54b2,
    },
    Named {
        path: "iteratorCloseNormal",
        hash: 0x7c81c0f0d8137a00e625225dbea9944d,
    },
    Named {
        path: "iteratorCloseNormal",
        hash: 0xb45e7b0ee25dfa805e1e186b01b4cfeb,
    },
    Named {
        path: "iteratorDo",
        hash: 0x142a48a8dae49ba23deee13b2737d9b7,
    },
    Named {
        path: "iteratorDo",
        hash: 0x258391aa47cf1e7069cdc6c58bd2aaa4,
    },
    Named {
        path: "iteratorFromArray",
        hash: 0x50f79aab1d02207d54d52d073220d6c9,
    },
    Named {
        path: "iteratorFromArray",
        hash: 0x67b4132a2a1a68a1144f9072d62c475e,
    },
    Named {
        path: "iteratorMapOrFilter",
        hash: 0xae4f99b36b2ebff629201f4ceead4a77,
    },
    Named {
        path: "iteratorMapOrFilter",
        hash: 0xdc846524f8d761eac3b720d61603c32e,
    },
    Named {
        path: "iteratorPrototype",
        hash: 0x0570c151e8801ce1ce4c2034ee2125a2,
    },
    Named {
        path: "iteratorPrototype",
        hash: 0x07b407cd6143ce90e3c32b46939d5616,
    },
    Named {
        path: "iteratorResult",
        hash: 0x5d7904fba8c51e80e6f3bd5bd9bebf4b,
    },
    Named {
        path: "iteratorResult",
        hash: 0x76999ee7ed1654631c4ae8092dcf1c68,
    },
    Named {
        path: "iteratorTakeOrDrop",
        hash: 0xd82e97ca413306c225b9105bfe771c90,
    },
    Named {
        path: "lazyIteratorPrototype",
        hash: 0x7d1016b8ca164152081d146beee2d283,
    },
    Named {
        path: "makeAsyncIterator",
        hash: 0x6e224ee0f4d034bd19dad2ed496130c1,
    },
    Named {
        path: "makeAsyncIterator",
        hash: 0x780d6698b30ec0824c8eb202179ab7c4,
    },
    Named {
        path: "makeIterator",
        hash: 0xc5b1e78adc62af15074cbe895a411586,
    },
    Named {
        path: "objectCreate",
        hash: 0x9d28425c6963383987945597c00bc647,
    },
    Named {
        path: "owns",
        hash: 0x3823c9f6fa2539cc80d200e5b95cc301,
    },
    Named {
        path: "polyfill",
        hash: 0x3b35e93a60321044736b38d7435f5f9c,
    },
    Named {
        path: "polyfill",
        hash: 0xcde8dc1f6bbee826c1ffebdb307c8bbc,
    },
    Named {
        path: "polyfillIsolated",
        hash: 0x906a955a4d5773cb79d3bc5503b81f7c,
    },
    Named {
        path: "polyfillIsolated",
        hash: 0xe5cd0b18b3f3cb8c0d33d3ae14b5319f,
    },
    Named {
        path: "polyfillTypedArrayMethod",
        hash: 0x26809b5265c4aca2335f0ff220722e65,
    },
    Named {
        path: "polyfillTypedArrayMethod",
        hash: 0xede34f788ab7707860c109384a0d43bc,
    },
    Named {
        path: "polyfillUnisolated",
        hash: 0x6f0faaef86d542806196117edec139c9,
    },
    Named {
        path: "polyfillUnisolated",
        hash: 0xc9a62c895910d22b9ee87ce24cc65a55,
    },
    Named {
        path: "polyfills",
        hash: 0x1cac7e3cbc3218f8d1840ca529474114,
    },
    Named {
        path: "propertyToPolyfillSymbol",
        hash: 0x1cac7e3cbc3218f8d1840ca529474114,
    },
    Named {
        path: "scope",
        hash: 0x1cac7e3cbc3218f8d1840ca529474114,
    },
    Named {
        path: "setPrototypeOf",
        hash: 0x5255a2956b8c049287b762824633d2ec,
    },
    Named {
        path: "toIntegerOrInfinity",
        hash: 0x193a7e8ca65872b13c0266d007b87c6e,
    },
    Named {
        path: "toIntegerOrInfinity",
        hash: 0x78a3ab6b2643658f6b87fb4791bd8a8d,
    },
    Named {
        path: "toIteratorLimit",
        hash: 0x6594a26cdec4614f1a1628587508a3aa,
    },
    Named {
        path: "toObject",
        hash: 0xe9d0029486c50ec980f15b2fb05a6faa,
    },
    Named {
        path: "underscoreProtoCanBeSet",
        hash: 0x2522811d2ed8a3930449f1eec84dca93,
    },
    Named {
        path: "underscoreProtoCanBeSet",
        hash: 0x805f07231baafe65bc93a4b88f7352ac,
    },
    Named {
        path: "validateIteratorCallback",
        hash: 0x654f0243afcf0f17acef978dfbb25185,
    },
];

pub const RENAMED: &[Renamed] = &[
    Renamed {
        hash: 0x8fd10f438bbb30ffe860b415e78a7203,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x966e5223d6d596981a0afed5f1896957,
        role: None,
        external: &[0x8fd10f438bbb30ffe860b415e78a7203],
    },
    Renamed {
        hash: 0xb21e5a342b8aa4794fd5998ada7fc911,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x5c93964263e66148770bfdf14c8f1e82,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x87ad7769a377cc897846d844fd5cc697,
        role: Some(Role::Global),
        external: &[0x5c93964263e66148770bfdf14c8f1e82],
    },
    Renamed {
        hash: 0x93eacec777287699eb5d5c0d787bda85,
        role: Some(Role::Polyfill),
        external: &[
            0x87ad7769a377cc897846d844fd5cc697,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
    Renamed {
        hash: 0x811259365eb88b43ac63b320e35d4da1,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x467533a4fbdec23bf2f1704cac5e0cc0,
        role: Some(Role::MakeIterator),
        external: &[0x811259365eb88b43ac63b320e35d4da1],
    },
    Renamed {
        hash: 0x183484914f015e94ee18e285fcf1c1f4,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x5e64c9a3d098ca768287f59231d31602,
        role: None,
        external: &[
            0x183484914f015e94ee18e285fcf1c1f4,
            0x8fd10f438bbb30ffe860b415e78a7203,
        ],
    },
    Renamed {
        hash: 0x183da78b912a4ac84895e68f3022a813,
        role: Some(Role::IteratorClose),
        external: &[],
    },
    Renamed {
        hash: 0x5a66fc8b3657600045f79165f1d5b510,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x4eba229a8e1f3aa11e87f3267dfa0e82,
        role: None,
        external: &[0x966e5223d6d596981a0afed5f1896957],
    },
    Renamed {
        hash: 0x55022cbd209402aa22cec1f0160b2d15,
        role: None,
        external: &[],
    },
    Renamed {
        hash: 0x34556ff84097a3865ef724abd7a68b5a,
        role: Some(Role::ArrayFromIterable),
        external: &[0x467533a4fbdec23bf2f1704cac5e0cc0],
    },
    Renamed {
        hash: 0x021bd312fa477f88c518c226c0429ca3,
        role: None,
        external: &[],
    },
];

pub const FACTORIES: &[Factory] = &[
    Factory {
        target: "Iterator",
        hash: 0x51631ee4b0b506f30d3b256d04987f20,
        external: &[],
    },
    Factory {
        target: "Iterator",
        hash: 0x6a647abe6e117e568cf7a1dbaf958ddd,
        external: &[],
    },
    Factory {
        target: "Iterator",
        hash: 0xe9be9532d62348f0567706544d72c8a1,
        external: &[0xb21e5a342b8aa4794fd5998ada7fc911],
    },
    Factory {
        target: "Map",
        hash: 0x21f06e9a232a5179ad36a5018ede382c,
        external: &[],
    },
    Factory {
        target: "Map",
        hash: 0x49b19079692d616fbbad9021d6af936f,
        external: &[
            0x966e5223d6d596981a0afed5f1896957,
            0x5a66fc8b3657600045f79165f1d5b510,
            0x467533a4fbdec23bf2f1704cac5e0cc0,
        ],
    },
    Factory {
        target: "Map",
        hash: 0x72eb72c575817c05000b2c91ed921636,
        external: &[
            0x966e5223d6d596981a0afed5f1896957,
            0x5a66fc8b3657600045f79165f1d5b510,
            0x467533a4fbdec23bf2f1704cac5e0cc0,
        ],
    },
    Factory {
        target: "Map",
        hash: 0xbdd301601953d320a856dbafc20bb500,
        external: &[],
    },
    Factory {
        target: "Map",
        hash: 0xd5332a4b685f560765067940efde58df,
        external: &[
            0x5e64c9a3d098ca768287f59231d31602,
            0x5a66fc8b3657600045f79165f1d5b510,
            0x467533a4fbdec23bf2f1704cac5e0cc0,
        ],
    },
    Factory {
        target: "Promise",
        hash: 0x5e76a62bdc5a842ceee2be914301d0f4,
        external: &[],
    },
    Factory {
        target: "Promise",
        hash: 0x60c9662ef6eaa6af525c7cd299b97414,
        external: &[],
    },
    Factory {
        target: "Reflect.construct",
        hash: 0xe0ed9d7928ed59207857a72384aa93af,
        external: &[],
    },
    Factory {
        target: "Set",
        hash: 0x7999c4e24bd84e6a68109c9c1cb61c14,
        external: &[0x467533a4fbdec23bf2f1704cac5e0cc0],
    },
    Factory {
        target: "Set",
        hash: 0x9a76c95072dd86f6bddf6c52a000edff,
        external: &[],
    },
    Factory {
        target: "Set",
        hash: 0xad7196b4c5e297d9c3d63fde5fc6645c,
        external: &[],
    },
    Factory {
        target: "Set",
        hash: 0xd86579b929eeb2f04acda07368ecee69,
        external: &[0x467533a4fbdec23bf2f1704cac5e0cc0],
    },
    Factory {
        target: "WeakMap",
        hash: 0x70b2da348a8eb8e4066a1fea4f449ad9,
        external: &[
            0x467533a4fbdec23bf2f1704cac5e0cc0,
            0x5a66fc8b3657600045f79165f1d5b510,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
    Factory {
        target: "WeakMap",
        hash: 0xa27cb9a25b1bc95ceceed57848d55089,
        external: &[],
    },
    Factory {
        target: "WeakMap",
        hash: 0xbbebcb47aa00169e3da0f2fcbb0cf305,
        external: &[],
    },
    Factory {
        target: "WeakMap",
        hash: 0xcabf7658e686fb85cdc54931e7ca4fa7,
        external: &[
            0x467533a4fbdec23bf2f1704cac5e0cc0,
            0x5a66fc8b3657600045f79165f1d5b510,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
    Factory {
        target: "WeakMap",
        hash: 0xfedf2ce0da9e58b53c2f9e25ff200471,
        external: &[
            0x467533a4fbdec23bf2f1704cac5e0cc0,
            0x5a66fc8b3657600045f79165f1d5b510,
            0xb21e5a342b8aa4794fd5998ada7fc911,
        ],
    },
];

pub const INERT: &[u128] = &[
    0x3eb59c5b834a48b8381f86d38179932c,
    0xf0613898d7c06dbc484f7a5dee942977,
];

pub fn inert(hash: u128) -> bool {
    INERT.contains(&hash)
}

pub fn named(path: &str, hash: u128) -> bool {
    NAMED
        .iter()
        .any(|known| known.hash == hash && known.path == path)
}

pub fn renamed(hash: u128) -> Option<&'static Renamed> {
    RENAMED.iter().find(|known| known.hash == hash)
}

pub fn factory(target: &str, hash: u128) -> Option<&'static Factory> {
    FACTORIES
        .iter()
        .find(|known| known.hash == hash && known.target == target)
}

pub fn role_of_path(path: &str) -> Option<Role> {
    match path {
        "global" => Some(Role::Global),
        "polyfill" => Some(Role::Polyfill),
        "makeIterator" => Some(Role::MakeIterator),
        "arrayFromIterable" => Some(Role::ArrayFromIterable),
        "iteratorClose" => Some(Role::IteratorClose),
        _ => None,
    }
}

#[cfg(feature = "test-hooks")]
mod recording {
    use std::cell::RefCell;

    thread_local! {
        static SEEN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }

    pub fn record_for_tests(on: bool) {
        SEEN.with(|seen| *seen.borrow_mut() = on.then(Vec::new));
    }

    pub fn take_for_tests() -> Vec<String> {
        SEEN.with(|seen| {
            seen.borrow_mut()
                .as_mut()
                .map(std::mem::take)
                .unwrap_or_default()
        })
    }

    pub fn record(line: impl FnOnce() -> String) {
        SEEN.with(|seen| {
            if let Some(seen) = seen.borrow_mut().as_mut() {
                seen.push(line());
            }
        });
    }
}

#[cfg(feature = "test-hooks")]
pub use recording::{record, record_for_tests, take_for_tests};

#[cfg(not(feature = "test-hooks"))]
pub fn record(_line: impl FnOnce() -> String) {}
