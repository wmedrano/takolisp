use std::{any::Any, collections::HashSet, fmt};

use crate::{
    Heap,
    builtins::math::{VisitedKey, vals_equal_rec},
    error::VmErrorKind,
    val::Val,
};

/// Trait implemented by Rust types exposed as first-class values in the VM.
pub trait CustomType: fmt::Debug + Send + Sync + 'static {
    /// Type name returned by `(type-of x)` and used in [`VmErrorKind::InvalidType`].
    const TYPE_NAME: &'static str;

    /// Structural equality for `=` when both operands have type `Self` and
    /// distinct handles (identical handles always compare equal).
    /// Defaults to `Ok(false)` (identity-only equality).
    fn eq(&self, _other: &Self, _ctx: &mut EqContext<'_>) -> Result<bool, VmErrorKind> {
        Ok(false)
    }
}

/// Equality context passed to [`CustomType::eq`].
pub struct EqContext<'a> {
    heap: &'a Heap,
    visited: &'a mut HashSet<VisitedKey>,
}

impl<'a> EqContext<'a> {
    pub(crate) fn new(heap: &'a Heap, visited: &'a mut HashSet<VisitedKey>) -> Self {
        Self { heap, visited }
    }

    pub fn heap(&self) -> &'a Heap {
        self.heap
    }

    /// Compares two child [`Val`]s for structural equality with cycle detection.
    pub fn vals_equal(&mut self, lhs: Val, rhs: Val) -> Result<bool, VmErrorKind> {
        vals_equal_rec(self.heap, &lhs, &rhs, self.visited)
    }
}

trait ErasedCustom: Any + fmt::Debug + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn type_name(&self) -> &'static str;
    fn eq_erased(
        &self,
        other: &dyn ErasedCustom,
        ctx: &mut EqContext<'_>,
    ) -> Result<bool, VmErrorKind>;
}

impl<T: CustomType> ErasedCustom for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn type_name(&self) -> &'static str {
        T::TYPE_NAME
    }

    fn eq_erased(
        &self,
        other: &dyn ErasedCustom,
        ctx: &mut EqContext<'_>,
    ) -> Result<bool, VmErrorKind> {
        let Some(other) = other.as_any().downcast_ref::<T>() else {
            return Ok(false);
        };
        <T as CustomType>::eq(self, other, ctx)
    }
}

/// Type-erased heap storage wrapper for a [`CustomType`] value.
pub struct CustomObject {
    inner: Box<dyn ErasedCustom>,
}

impl CustomObject {
    pub fn new<T: CustomType>(value: T) -> Self {
        Self {
            inner: Box::new(value),
        }
    }

    pub fn type_name(&self) -> &'static str {
        self.inner.type_name()
    }

    pub fn is<T: CustomType>(&self) -> bool {
        self.inner.as_any().is::<T>()
    }

    pub fn downcast_ref<T: CustomType>(&self) -> Option<&T> {
        self.inner.as_any().downcast_ref::<T>()
    }

    pub fn downcast_mut<T: CustomType>(&mut self) -> Option<&mut T> {
        self.inner.as_any_mut().downcast_mut::<T>()
    }

    pub(crate) fn eq_erased(
        &self,
        other: &Self,
        ctx: &mut EqContext<'_>,
    ) -> Result<bool, VmErrorKind> {
        self.inner.eq_erased(&*other.inner, ctx)
    }
}

impl fmt::Debug for CustomObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.inner, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InvalidHandle, Module, ModuleId, Vm, symbol, val::function::NativeFunction};

    #[derive(Debug)]
    struct Point {
        x: i64,
        y: i64,
    }

    impl CustomType for Point {
        const TYPE_NAME: &'static str = "point";

        fn eq(&self, other: &Self, _ctx: &mut EqContext<'_>) -> Result<bool, VmErrorKind> {
            Ok(self.x == other.x && self.y == other.y)
        }
    }

    #[derive(Debug)]
    struct OpaqueTag(#[expect(dead_code)] u32);

    impl CustomType for OpaqueTag {
        const TYPE_NAME: &'static str = "opaque-tag";
    }

    #[test]
    fn custom_object_heap_and_vm_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CustomObject>();
        assert_send_sync::<Heap>();
        assert_send_sync::<Vm>();
    }

    #[test]
    fn custom_val_allocates_and_downcasts_to_concrete_type() {
        let mut heap = Heap::default();
        let val = Val::custom(&mut heap.custom, Point { x: 3, y: 4 }).unwrap();
        let point = val.try_as_custom::<Point>(&heap.custom).unwrap();
        assert_eq!(point.x, 3);
        assert_eq!(point.y, 4);
    }

    #[test]
    fn custom_val_mutates_in_place_through_shared_handles() {
        let mut heap = Heap::default();
        let a = Val::custom(&mut heap.custom, Point { x: 1, y: 2 }).unwrap();
        let b = a;

        let point = a.try_as_custom_mut::<Point>(&mut heap.custom).unwrap();
        point.x = 10;
        point.y = 20;

        let aliased = b.try_as_custom::<Point>(&heap.custom).unwrap();
        assert_eq!((aliased.x, aliased.y), (10, 20));
    }

    #[test]
    fn custom_val_type_predicate_distinguishes_matching_and_other_types() {
        let mut heap = Heap::default();
        let point = Val::custom(&mut heap.custom, Point { x: 1, y: 2 }).unwrap();
        let tag = Val::custom(&mut heap.custom, OpaqueTag(7)).unwrap();

        assert_eq!(point.is_custom::<Point>(&heap.custom), Ok(true));
        assert_eq!(point.is_custom::<OpaqueTag>(&heap.custom), Ok(false));
        assert_eq!(tag.is_custom::<Point>(&heap.custom), Ok(false));
        assert_eq!(Val::Int(1).is_custom::<Point>(&heap.custom), Ok(false));
    }

    #[test]
    fn custom_val_downcast_with_wrong_custom_type_returns_invalid_type() {
        let mut heap = Heap::default();
        let tag = Val::custom(&mut heap.custom, OpaqueTag(7)).unwrap();

        assert_eq!(
            tag.try_as_custom::<Point>(&heap.custom).unwrap_err(),
            VmErrorKind::InvalidType {
                expected: "point",
                actual: tag,
            }
        );
        assert_eq!(
            tag.try_as_custom_mut::<Point>(&mut heap.custom)
                .unwrap_err(),
            VmErrorKind::InvalidType {
                expected: "point",
                actual: tag,
            }
        );
    }

    #[test]
    fn custom_val_downcast_on_non_custom_val_returns_invalid_type() {
        let mut heap = Heap::default();
        assert_eq!(
            Val::Int(42)
                .try_as_custom::<Point>(&heap.custom)
                .unwrap_err(),
            VmErrorKind::InvalidType {
                expected: "point",
                actual: Val::Int(42),
            }
        );
        assert_eq!(
            Val::Nil
                .try_as_custom_mut::<Point>(&mut heap.custom)
                .unwrap_err(),
            VmErrorKind::InvalidType {
                expected: "point",
                actual: Val::Nil,
            }
        );
    }

    #[test]
    fn stale_custom_handle_returns_invalid_handle_on_access_and_predicate() {
        let mut other = Heap::default();
        let foreign = Val::custom(&mut other.custom, Point { x: 1, y: 2 }).unwrap();
        let mut heap = Heap::default();

        assert_eq!(foreign.is_custom::<Point>(&heap.custom), Err(InvalidHandle));
        assert_eq!(
            foreign.try_as_custom::<Point>(&heap.custom).unwrap_err(),
            VmErrorKind::InvalidHandle
        );
        assert_eq!(
            foreign
                .try_as_custom_mut::<Point>(&mut heap.custom)
                .unwrap_err(),
            VmErrorKind::InvalidHandle
        );
    }

    #[test]
    fn custom_val_is_truthy() {
        let mut heap = Heap::default();
        let val = Val::custom(&mut heap.custom, OpaqueTag(0)).unwrap();
        assert!(!val.is_falsey());
    }

    #[test]
    fn custom_val_displays_with_type_name_and_debug_format() {
        let mut heap = Heap::default();
        let tag = Val::custom(&mut heap.custom, OpaqueTag(9)).unwrap();

        assert_eq!(tag.formatted(&heap).to_string(), "#<opaque-tag>");
        assert_eq!(
            format!("{:?}", tag.formatted(&heap)),
            "Custom(OpaqueTag(9))"
        );
    }

    #[test]
    fn stale_custom_handle_displays_and_debug_formats_without_panicking() {
        let mut other = Heap::default();
        let foreign = Val::custom(&mut other.custom, Point { x: 1, y: 2 }).unwrap();
        let heap = Heap::default();

        assert_eq!(foreign.formatted(&heap).to_string(), "#<custom#0>");
        assert_eq!(
            format!("{:?}", foreign.formatted(&heap)),
            "Custom(Handle(#0:0))"
        );
    }

    #[test]
    fn custom_val_without_heap_displays_handle_placeholder() {
        let mut heap = Heap::default();
        let point = Val::custom(&mut heap.custom, Point { x: 1, y: 2 }).unwrap();
        let err = VmErrorKind::InvalidType {
            expected: "int",
            actual: point,
        };
        assert_eq!(
            err.to_string(),
            "invalid type: expected int, got #<custom#0>"
        );
    }

    #[test]
    fn end_to_end_native_functions_create_read_and_mutate_custom_type() {
        fn make_point(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
            let [x, y] = args else {
                return Err(VmErrorKind::MissingArgument);
            };
            let x = x.try_as_int()?;
            let y = y.try_as_int()?;
            Ok(Val::custom(&mut heap.custom, Point { x, y })?)
        }

        fn point_x(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
            let [p] = args else {
                return Err(VmErrorKind::MissingArgument);
            };
            Ok(Val::Int(p.try_as_custom::<Point>(&heap.custom)?.x))
        }

        fn move_point(heap: &mut Heap, args: &[Val]) -> Result<Val, VmErrorKind> {
            let [p, dx, dy] = args else {
                return Err(VmErrorKind::MissingArgument);
            };
            let dx = dx.try_as_int()?;
            let dy = dy.try_as_int()?;
            let point = p.try_as_custom_mut::<Point>(&mut heap.custom)?;
            point.x += dx;
            point.y += dy;
            Ok(*p)
        }

        static MAKE_POINT: NativeFunction = NativeFunction::new("make", make_point, "");
        static POINT_X: NativeFunction = NativeFunction::new("x", point_x, "");
        static MOVE_POINT: NativeFunction = NativeFunction::new("move!", move_point, "");

        let mut vm = Vm::new();
        let mod_id = ModuleId::internal(symbol!("geom"));
        let module = Module::with_values(
            mod_id.clone(),
            [
                (symbol!("make"), Val::NativeFunction(&MAKE_POINT)),
                (symbol!("x"), Val::NativeFunction(&POINT_X)),
                (symbol!("move!"), Val::NativeFunction(&MOVE_POINT)),
            ],
        );
        vm.heap_mut().modules.insert(mod_id, module);

        let result = vm
            .eval_str(
                "
                (import geom)
                (define p (geom.make 3 4))
                (geom.move! p 7 -1)
                (list (type-of p) (geom.x p) (str p) (= p (geom.make 10 3)))
                ",
            )
            .unwrap();
        assert_eq!(
            result.formatted(vm.heap()).to_string(),
            r##"(point 10 "#<point>" #true)"##
        );
    }
}
