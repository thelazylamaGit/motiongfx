//! The kinds of object a world holds, and how each is stored.

mod circle;
mod group;
mod rectangle;

pub use circle::Circle;
pub use group::Group;
pub use rectangle::{Rectangle, anchor};

use crate::storage::Table;

/// A kind of object a [`World`](crate::World) can hold, such as
/// [`Rectangle`]. Implemented by this crate's kinds only, for now.
pub trait Kind: sealed::Stored {}

/// Which table, and which row of it, draws a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draws {
    /// A group: nothing of its own, only its children.
    Nothing,
    Rectangle(u32),
    Circle(u32),
}

/// Every kind's table.
#[derive(Debug, Default, Clone)]
pub struct Kinds {
    pub rectangles: Table<Rectangle>,
    pub circles: Table<Circle>,
}

impl Kinds {
    /// Removes the row `draws` names. Returns the node slot whose row
    /// moved into its place, and that row, so the node can be told.
    pub fn remove(&mut self, draws: Draws) -> Option<(u32, Draws)> {
        match draws {
            Draws::Nothing => None,
            Draws::Rectangle(row) => {
                let (_, moved) = self.rectangles.swap_remove(row);
                moved.map(|node| (node, Draws::Rectangle(row)))
            }
            Draws::Circle(row) => {
                let (_, moved) = self.circles.swap_remove(row);
                moved.map(|node| (node, Draws::Circle(row)))
            }
        }
    }

    pub fn any_changed(&self) -> bool {
        self.rectangles.changes().any()
            || self.circles.changes().any()
    }

    pub fn clear_changes(&mut self) {
        self.rectangles.clear_changes();
        self.circles.clear_changes();
    }
}

mod sealed {
    use super::{Draws, Kinds};

    /// How a kind is kept in [`Kinds`]. Sealed: outside crates can name
    /// [`Kind`](super::Kind) but not implement it.
    pub trait Stored: Sized + 'static {
        /// Stores `value` for node slot `node`.
        #[doc(hidden)]
        fn insert(kinds: &mut Kinds, node: u32, value: Self)
        -> Draws;
        /// The value a node drawing `draws` holds, if it is of this kind.
        #[doc(hidden)]
        fn get(kinds: &Kinds, draws: Draws) -> Option<&Self>;
        /// The same, mutably, marked changed.
        #[doc(hidden)]
        fn get_mut(
            kinds: &mut Kinds,
            draws: Draws,
        ) -> Option<&mut Self>;
    }
}

/// Implements [`Kind`] for a type stored in one of [`Kinds`]' tables.
macro_rules! stored_in {
    ($kind:ident, $table:ident) => {
        impl crate::kinds::sealed::Stored for $kind {
            fn insert(
                kinds: &mut crate::kinds::Kinds,
                node: u32,
                value: Self,
            ) -> crate::kinds::Draws {
                crate::kinds::Draws::$kind(
                    kinds.$table.push(node, value),
                )
            }
            fn get(
                kinds: &crate::kinds::Kinds,
                draws: crate::kinds::Draws,
            ) -> Option<&Self> {
                match draws {
                    crate::kinds::Draws::$kind(row) => {
                        Some(kinds.$table.get(row))
                    }
                    _ => None,
                }
            }
            fn get_mut(
                kinds: &mut crate::kinds::Kinds,
                draws: crate::kinds::Draws,
            ) -> Option<&mut Self> {
                match draws {
                    crate::kinds::Draws::$kind(row) => {
                        Some(kinds.$table.get_mut(row))
                    }
                    _ => None,
                }
            }
        }
        impl crate::kinds::Kind for $kind {}
    };
}
pub(crate) use stored_in;
