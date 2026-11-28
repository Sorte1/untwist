use std::rc::Rc;

use rustc_hash::FxHashSet;

use crate::bail::Bail;
use crate::interp::sink::Watch;
use crate::interp::Interp;
use crate::value::{Eval, NativeId, ObjRef, Value};

const OLD_OBJECT_NATIVE: &str = "a native that may write to an object the run did not create";

pub(crate) struct FreshWatch {
    old: FxHashSet<usize>,
    readers: FxHashSet<NativeId>,
    touched: bool,
}

impl FreshWatch {
    fn is_old(&self, obj: &ObjRef<'_>) -> bool {
        self.old.contains(&(Rc::as_ptr(obj) as usize))
    }

    fn holds_old(&self, value: &Value<'_>) -> bool {
        value.as_object().is_some_and(|obj| self.is_old(obj))
    }
}

impl<'a> Interp<'a> {
    pub(crate) fn watch_fresh_objects(&mut self) {
        let readers = super::sink::reader_natives(self);
        self.fresh = Some(Box::new(FreshWatch {
            old: self.realm.live_object_addresses(),
            readers,
            touched: false,
        }));
        self.watch = Watch::Fresh;
    }

    pub(crate) fn touched_old_object(&self) -> bool {
        self.fresh.as_ref().is_none_or(|fresh| fresh.touched)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn fresh_write(&mut self, obj: &ObjRef<'a>) {
        if let Some(fresh) = self.fresh.as_mut() {
            fresh.touched |= fresh.is_old(obj);
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn fresh_native(
        &mut self,
        id: NativeId,
        this: &Value<'a>,
        args: &[Value<'a>],
    ) -> Eval<'a, ()> {
        let Some(fresh) = self.fresh.as_ref() else {
            return Err(Bail::Unsupported(&OLD_OBJECT_NATIVE).into());
        };
        let admitted = self.realm.is_pure_native(id)
            || fresh.readers.contains(&id)
            || (!fresh.holds_old(this) && !args.iter().any(|arg| fresh.holds_old(arg)));
        match admitted {
            true => Ok(()),
            false => Err(Bail::Unsupported(&OLD_OBJECT_NATIVE).into()),
        }
    }
}
