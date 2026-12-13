use std::{
    cell::{Ref, RefCell, RefMut},
    fmt,
    hash::{Hash, Hasher},
    ops::{Deref, DerefMut},
    rc::Rc,
};

/// Shared immutable reference-counted container.
///
/// Currently backed by [`Rc`] (single-threaded); callers interact only with
/// this wrapper so the backing representation can change without affecting
/// downstream code.
pub struct Shared<T: ?Sized>(Rc<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Rc::new(value))
    }
}

impl<T: ?Sized> Shared<T> {
    pub fn ptr_eq(this: &Self, other: &Self) -> bool {
        Rc::ptr_eq(&this.0, &other.0)
    }

    pub fn ptr_addr(this: &Self) -> usize {
        (Rc::as_ptr(&this.0) as *const ()).addr()
    }

    pub fn strong_count(this: &Self) -> usize {
        Rc::strong_count(&this.0)
    }
}

impl<T: ?Sized> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T: ?Sized> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: ?Sized> AsRef<T> for Shared<T> {
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T: ?Sized> std::borrow::Borrow<T> for Shared<T> {
    fn borrow(&self) -> &T {
        &self.0
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl<T: ?Sized + fmt::Display> fmt::Display for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, f)
    }
}

impl<T: ?Sized + PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Self::ptr_eq(self, other) || *self.0 == *other.0
    }
}

impl<T: ?Sized + Eq> Eq for Shared<T> {}

impl<T: ?Sized + Hash> Hash for Shared<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (*self.0).hash(state);
    }
}

impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl Default for Shared<str> {
    fn default() -> Self {
        Self::from("")
    }
}

impl<T> Default for Shared<[T]> {
    fn default() -> Self {
        Self::from(Vec::new())
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T> FromIterator<T> for Shared<[T]> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self(Rc::from_iter(iter))
    }
}

impl From<&str> for Shared<str> {
    fn from(value: &str) -> Self {
        Self(Rc::from(value))
    }
}

impl From<&str> for Shared<String> {
    fn from(value: &str) -> Self {
        Self::new(value.to_owned())
    }
}

impl From<String> for Shared<str> {
    fn from(value: String) -> Self {
        Self(Rc::from(value))
    }
}

impl<T> From<Vec<T>> for Shared<[T]> {
    fn from(value: Vec<T>) -> Self {
        Self(Rc::from(value))
    }
}

impl<T, const N: usize> From<[T; N]> for Shared<[T]> {
    fn from(value: [T; N]) -> Self {
        Self(Rc::from(value))
    }
}

impl<T: Clone> From<&[T]> for Shared<[T]> {
    fn from(value: &[T]) -> Self {
        Self(Rc::from(value))
    }
}

/// Guard granting immutable access to the value inside a [`SharedMut`].
pub struct SharedRef<'a, T: ?Sized>(Ref<'a, T>);

impl<T: ?Sized> Deref for SharedRef<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for SharedRef<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl<T: ?Sized + fmt::Display> fmt::Display for SharedRef<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, f)
    }
}

/// Guard granting mutable access to the value inside a [`SharedMut`].
pub struct SharedRefMut<'a, T: ?Sized>(RefMut<'a, T>);

impl<T: ?Sized> Deref for SharedRefMut<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T: ?Sized> DerefMut for SharedRefMut<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for SharedRefMut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl<T: ?Sized + fmt::Display> fmt::Display for SharedRefMut<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, f)
    }
}

/// Shared mutable reference-counted container.
///
/// Currently backed by [`Rc<RefCell<T>>`] (single-threaded); callers interact
/// only with this wrapper and its guard types so the backing representation
/// can change without affecting downstream code.
pub struct SharedMut<T: ?Sized>(Rc<RefCell<T>>);

impl<T> SharedMut<T> {
    pub fn new(value: T) -> Self {
        Self(Rc::new(RefCell::new(value)))
    }
}

impl<T: ?Sized> SharedMut<T> {
    pub fn borrow(&self) -> SharedRef<'_, T> {
        SharedRef(self.0.borrow())
    }

    pub fn borrow_mut(&self) -> SharedRefMut<'_, T> {
        SharedRefMut(self.0.borrow_mut())
    }

    pub fn try_borrow(&self) -> Result<SharedRef<'_, T>, BorrowError> {
        self.0.try_borrow().map(SharedRef).map_err(|_| BorrowError)
    }

    pub fn try_borrow_mut(&self) -> Result<SharedRefMut<'_, T>, BorrowMutError> {
        self.0
            .try_borrow_mut()
            .map(SharedRefMut)
            .map_err(|_| BorrowMutError)
    }

    pub fn ptr_eq(this: &Self, other: &Self) -> bool {
        Rc::ptr_eq(&this.0, &other.0)
    }

    pub fn ptr_addr(this: &Self) -> usize {
        (Rc::as_ptr(&this.0) as *const ()).addr()
    }

    pub fn strong_count(this: &Self) -> usize {
        Rc::strong_count(&this.0)
    }
}

impl<T: ?Sized> Clone for SharedMut<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for SharedMut<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.try_borrow() {
            Ok(value) => fmt::Debug::fmt(&*value, f),
            Err(_) => f.write_str("<borrowed>"),
        }
    }
}

impl<T: ?Sized + PartialEq> PartialEq for SharedMut<T> {
    fn eq(&self, other: &Self) -> bool {
        Self::ptr_eq(self, other) || *self.borrow() == *other.borrow()
    }
}

impl<T: ?Sized + Eq> Eq for SharedMut<T> {}

impl<T: Default> Default for SharedMut<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for SharedMut<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

/// Error returned by [`SharedMut::try_borrow`] when the value is already
/// mutably borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorrowError;

impl fmt::Display for BorrowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("already mutably borrowed")
    }
}

impl std::error::Error for BorrowError {}

/// Error returned by [`SharedMut::try_borrow_mut`] when the value is already
/// borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorrowMutError;

impl fmt::Display for BorrowMutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("already borrowed")
    }
}

impl std::error::Error for BorrowMutError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_clones_point_to_same_allocation() {
        let a: Shared<str> = Shared::from("hello");
        let b = a.clone();
        let c: Shared<str> = Shared::from("hello");

        assert!(Shared::ptr_eq(&a, &b));
        assert!(!Shared::ptr_eq(&a, &c));
        assert_eq!(Shared::strong_count(&a), 2);
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_eq!(&*a, "hello");

        drop(b);
        assert_eq!(Shared::strong_count(&a), 1);
    }

    #[test]
    fn shared_supports_slices_and_sized_values() {
        let slice: Shared<[i32]> = [1, 2, 3].into();
        assert_eq!(slice.as_ref(), &[1, 2, 3]);
        assert_eq!(Shared::<[i32]>::default().as_ref(), &[]);
        assert_eq!(Shared::<str>::default().as_ref(), "");

        let boxed = Shared::new(42);
        assert_eq!(*boxed, 42);
    }

    #[test]
    fn shared_mut_shares_mutations_across_clones() {
        let a = SharedMut::new(vec![1, 2]);
        let b = a.clone();

        assert!(SharedMut::ptr_eq(&a, &b));
        assert_eq!(SharedMut::ptr_addr(&a), SharedMut::ptr_addr(&b));
        assert_eq!(SharedMut::strong_count(&a), 2);

        b.borrow_mut().push(3);
        assert_eq!(&*a.borrow(), &[1, 2, 3]);
        assert_eq!(a, b);

        drop(b);
        assert_eq!(SharedMut::strong_count(&a), 1);
    }

    #[test]
    fn shared_mut_reports_borrow_conflicts_and_formats_safely() {
        let cell = SharedMut::new(vec![10]);

        {
            let _r1 = cell.borrow();
            let _r2 = cell.try_borrow().expect("multiple shared borrows allowed");
            assert_eq!(cell.try_borrow_mut().unwrap_err(), BorrowMutError);
        }

        {
            let mut w = cell.borrow_mut();
            assert_eq!(cell.try_borrow().unwrap_err(), BorrowError);
            assert_eq!(cell.try_borrow_mut().unwrap_err(), BorrowMutError);
            assert_eq!(format!("{cell:?}"), "<borrowed>");
            w.push(20);
        }

        assert_eq!(format!("{cell:?}"), "[10, 20]");
    }
}
