use crate::pipeline::bake::BakeClipCtx;
use crate::pipeline::sample::{PlanCtx, Sampler};

/// A type-erased per-clip bake function pointer.
#[derive(Debug, Clone, Copy)]
pub struct BakeClipFnPtr(*const ());

unsafe impl Send for BakeClipFnPtr {}
unsafe impl Sync for BakeClipFnPtr {}

impl BakeClipFnPtr {
    pub const fn new<W>(f: BakeClipFn<W>) -> Self {
        Self(f as *const ())
    }

    /// # Safety
    ///
    /// `W` must match the type used when constructing this pointer.
    pub const unsafe fn typed_unchecked<W>(&self) -> BakeClipFn<W> {
        unsafe {
            core::mem::transmute::<*const (), BakeClipFn<W>>(self.0)
        }
    }
}

/// A type-erased sample function pointer.
#[derive(Debug, Clone, Copy)]
pub struct PlanFnPtr(*const ());

unsafe impl Send for PlanFnPtr {}
unsafe impl Sync for PlanFnPtr {}

impl PlanFnPtr {
    pub const fn new<W>(f: PlanFn<W>) -> Self {
        Self(f as *const ())
    }

    /// # Safety
    ///
    /// `W` must match the type used when constructing this pointer.
    pub const unsafe fn typed_unchecked<W>(&self) -> PlanFn<W> {
        unsafe {
            core::mem::transmute::<*const (), PlanFn<W>>(self.0)
        }
    }
}

pub type BakeClipFn<W> = fn(BakeClipCtx<'_, W>);
pub type PlanFn<W> = fn(PlanCtx<'_>) -> Option<Sampler<W>>;
