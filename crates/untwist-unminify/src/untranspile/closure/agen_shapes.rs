use super::gen_shapes::{Method, MethodShape, Name, Part, Prop, Shape};

use Name::{L, P};

pub const WRAPPER: Part = Part::Named("AsyncGeneratorWrapper");
pub const RECORD: Part = Part::Named("AsyncGeneratorWrapper$ActionRecord");
pub const FRAME: Part = Part::Named("AsyncGeneratorWrapper$ExecutionFrame_");
pub const NODE: Part = Part::Named("AsyncGeneratorWrapper$ExecutionNode_");
pub const QUEUE: Part = Part::Named("AsyncGeneratorWrapper$ExecutionQueue_");
pub const ENQUEUE: Part = Part::Named("enqueueMethod_");
pub const RUN: Part = Part::Named("runFrame_");
pub const RUN_DELEGATE: Part = Part::Named("runDelegateFrame_");
pub const RUN_GENERATOR: Part = Part::Named("runGeneratorFrame_");
pub const DELEGATE_ERROR: Part = Part::Named("handleDelegateError_");
pub const REJECT_CLOSE: Part = Part::Named("rejectAndClose_");
pub const MAKE_ASYNC: Part = Part::Named("makeAsyncIterator");
pub const FROM_SYNC: Part = Part::Named("AsyncIteratorFromSyncWrapper");

const GENERATOR: Name = P(Prop::Named("generator_"));
const DELEGATE: Name = P(Prop::Named("delegate_"));
const EXECUTION: Name = P(Prop::Named("executionQueue_"));
const ON_RESULT: Name = P(Prop::Named("boundHandleDelegateResult_"));
const ON_ERROR: Name = P(Prop::Named("boundHandleDelegateError_"));
const ON_CLOSE: Name = P(Prop::Named("boundRejectAndClose_"));
const PARAM: Name = P(Prop::Named("param"));
const HEAD: Name = P(Prop::Named("head_"));
const TAIL: Name = P(Prop::Named("tail_"));

pub const WRAPPER_FIELDS: &[Prop] = &[
    Prop::Named("generator_"),
    Prop::Named("delegate_"),
    Prop::Named("executionQueue_"),
    Prop::Named("boundHandleDelegateResult_"),
    Prop::Named("boundHandleDelegateError_"),
    Prop::Named("boundRejectAndClose_"),
];

pub const QUEUE_FIELDS: &[Prop] = &[Prop::Named("head_"), Prop::Named("tail_")];

pub const TOP: &[Shape] = &[
    Shape {
        part: WRAPPER,
        hash: 0x2a329363b445bb0faf85052528b5a220,
        names: &[
            GENERATOR,
            DELEGATE,
            EXECUTION,
            L("asyncIterator"),
            ON_RESULT,
            L("first"),
            L("done"),
            L("method"),
            PARAM,
            L("value"),
            L("resolve"),
            L("drop"),
            ON_ERROR,
            ON_CLOSE,
        ],
        external: &[QUEUE, DELEGATE_ERROR, RUN, REJECT_CLOSE],
    },
    Shape {
        part: RECORD,
        hash: 0x43308bf5a96a7eadafdefc514911edb5,
        names: &[L("action"), L("value")],
        external: &[],
    },
    Shape {
        part: FRAME,
        hash: 0xc8341063487457e09c93b834e4f842e8,
        names: &[L("method"), PARAM, L("resolve"), L("reject")],
        external: &[],
    },
    Shape {
        part: NODE,
        hash: 0xfe29bf514d377c550b690d718ce301fd,
        names: &[L("frame"), L("next")],
        external: &[],
    },
    Shape {
        part: QUEUE,
        hash: 0xb8483144be5df5704e04bc80e98ef30c,
        names: &[TAIL, HEAD],
        external: &[],
    },
    Shape {
        part: ENQUEUE,
        hash: 0xa94d91b42af764a8c8dc5ab7c16ad44d,
        names: &[EXECUTION, HEAD, L("enqueue")],
        external: &[FRAME, RUN],
    },
    Shape {
        part: RUN,
        hash: 0xec044dc85e6850456052fe0cb303d2dd,
        names: &[EXECUTION, HEAD, DELEGATE],
        external: &[RUN_DELEGATE, RUN_GENERATOR, REJECT_CLOSE],
    },
    Shape {
        part: RUN_DELEGATE,
        hash: 0xef2cf147d09d5f5da7ae980530280dc7,
        names: &[
            DELEGATE,
            EXECUTION,
            L("first"),
            L("method"),
            PARAM,
            L("value"),
            L("resolve"),
            L("then"),
            ON_RESULT,
            ON_ERROR,
            L("catch"),
            ON_CLOSE,
        ],
        external: &[RECORD, DELEGATE_ERROR, RUN],
    },
    Shape {
        part: RUN_GENERATOR,
        hash: 0x9905290b837ba4a95b35be949793e1be,
        names: &[
            EXECUTION,
            L("first"),
            GENERATOR,
            L("method"),
            PARAM,
            L("value"),
            L("action"),
            L("resolve"),
            L("then"),
            L("done"),
            L("drop"),
            L("reject"),
            L("catch"),
            ON_CLOSE,
            DELEGATE,
        ],
        external: &[RECORD, RUN, MAKE_ASYNC],
    },
    Shape {
        part: DELEGATE_ERROR,
        hash: 0x56acecffa883b8689811a1656016b70c,
        names: &[EXECUTION, L("first"), DELEGATE, L("method"), PARAM],
        external: &[RUN],
    },
    Shape {
        part: REJECT_CLOSE,
        hash: 0x07720bc464a801dc7df18425fddd9ca1,
        names: &[
            EXECUTION,
            HEAD,
            L("first"),
            L("reject"),
            L("drop"),
            DELEGATE,
            GENERATOR,
        ],
        external: &[RUN],
    },
    Shape {
        part: MAKE_ASYNC,
        hash: 0x8bc0cc5b5237d68f8d0453cb46a524f5,
        names: &[L("asyncIterator"), L("call")],
        external: &[FROM_SYNC, Part::MakeIterator],
    },
    Shape {
        part: FROM_SYNC,
        hash: 0xa48ea9deb9dc13f288e5e97bd8f6ab23,
        names: &[
            L("resolve"),
            L("value"),
            L("then"),
            L("done"),
            L("asyncIterator"),
            L("iterator"),
            L("next"),
            L("call"),
        ],
        external: &[],
    },
];

pub const WRAPPER_METHODS: &[MethodShape] = &[
    MethodShape {
        method: Method::Named("next"),
        own: L("next"),
        hash: 0x561591bc7bedf61cd846b534db177173,
        names: &[],
        external: &[ENQUEUE],
    },
    MethodShape {
        method: Method::Named("return"),
        own: L("return"),
        hash: 0x102b76cacd255ee899d34a6648a7a650,
        names: &[],
        external: &[ENQUEUE, RECORD],
    },
    MethodShape {
        method: Method::Named("throw"),
        own: L("throw"),
        hash: 0x8b78e2397c03d52664306726c87606c1,
        names: &[],
        external: &[ENQUEUE],
    },
];

pub const QUEUE_METHODS: &[MethodShape] = &[
    MethodShape {
        method: Method::Named("first"),
        own: L("first"),
        hash: 0xdc56849135ca4158377bcf172919bb3c,
        names: &[HEAD, L("frame")],
        external: &[],
    },
    MethodShape {
        method: Method::Named("drop"),
        own: L("drop"),
        hash: 0xbb7addd2030562cee55cb2f989f84cc9,
        names: &[HEAD, L("next"), TAIL],
        external: &[],
    },
    MethodShape {
        method: Method::Named("enqueue"),
        own: L("enqueue"),
        hash: 0xb6827abc6a64df8695ccbd55cbcd5e55,
        names: &[TAIL, L("next"), HEAD],
        external: &[NODE],
    },
];
