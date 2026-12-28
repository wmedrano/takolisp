use std::{any::Any, fmt};

use crate::gc::GcTracer;

#[derive(Debug)]
pub struct CustomVal(Box<dyn CustomSealed>);

impl CustomVal {
    pub fn new<T: Custom>(v: T) -> Self {
        CustomVal(Box::new(v))
    }

    pub fn name(&self) -> &'static str {
        self.0.name()
    }

    pub fn is<T: Custom>(&self) -> bool {
        (self.0.as_ref() as &dyn Any).is::<T>()
    }

    pub fn get<T: Custom>(&self) -> Option<&T> {
        (self.0.as_ref() as &dyn Any).downcast_ref()
    }

    pub fn get_mut<T: Custom>(&mut self) -> Option<&mut T> {
        (self.0.as_mut() as &mut dyn Any).downcast_mut()
    }

    pub(crate) fn trace(&self, tracer: &mut GcTracer<'_>) {
        self.0.trace(tracer);
    }
}

impl fmt::Display for CustomVal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt_display(f)
    }
}

pub trait Custom: Send + Sync + Any + fmt::Debug {
    /// The type name displayed in Lisp values and returned by `type-of`.
    ///
    /// Prefer `kebab-case` (e.g., `"my-type"`) to match Lisp naming conventions.
    const NAME: &'static str;

    fn fmt_display(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#<custom {}>", Self::NAME)
    }

    /// Trace any [`crate::Val`]s stored inside this value so the garbage
    /// collector keeps them alive.
    ///
    /// Call [`GcTracer::trace`] for each held [`crate::Val`]. Types that do not
    /// store VM values can use the default no-op implementation.
    fn trace(&self, _tracer: &mut GcTracer<'_>) {}
}

trait CustomSealed: Send + Sync + Any + fmt::Debug {
    fn name(&self) -> &'static str;
    fn fmt_display(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result;
    fn trace(&self, tracer: &mut GcTracer<'_>);
}

impl<T: Custom> CustomSealed for T {
    fn name(&self) -> &'static str {
        T::NAME
    }

    fn fmt_display(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Custom::fmt_display(self, f)
    }

    fn trace(&self, tracer: &mut GcTracer<'_>) {
        Custom::trace(self, tracer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Foo(i32);
    impl Custom for Foo {
        const NAME: &'static str = "foo";
    }

    #[derive(Debug)]
    struct Bar(i32);
    impl Custom for Bar {
        const NAME: &'static str = "bar";

        fn fmt_display(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "#<bar {}>", self.0)
        }
    }

    #[test]
    fn get_and_is_match_stored_type_and_reject_mismatch() {
        let val = CustomVal::new(Foo(42));
        assert_eq!(val.name(), "foo");
        assert!(val.is::<Foo>());
        assert!(!val.is::<Bar>());
        assert_eq!(val.get::<Foo>().map(|f| f.0), Some(42));
        assert!(val.get::<Bar>().is_none());
    }

    #[test]
    fn get_mut_updates_matching_type_and_rejects_mismatch() {
        let mut val = CustomVal::new(Foo(1));
        assert!(val.get_mut::<Bar>().is_none());
        val.get_mut::<Foo>().unwrap().0 = 99;
        assert_eq!(val.get::<Foo>().map(|f| f.0), Some(99));
    }

    #[test]
    fn display_uses_default_or_custom_formatting() {
        let foo = CustomVal::new(Foo(42));
        let bar = CustomVal::new(Bar(7));
        assert_eq!(foo.to_string(), "#<custom foo>");
        assert_eq!(bar.to_string(), "#<bar 7>");
        assert_eq!(format!("{foo:?}"), "CustomVal(Foo(42))");
    }
}
