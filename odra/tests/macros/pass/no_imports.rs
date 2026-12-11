//! Modules and their types compile with nothing imported, in a `no_std` crate as a contract is:
//! the code generated for a module names `odra::module::Module` by its full path, so the user's
//! crate needs neither the prelude nor the trait in scope (#838, as #403 and #435 for the prelude's
//! types).
#![deny(warnings)]
#![no_std]
extern crate std;

#[odra::odra_type]
pub struct Point {
    pub x: u32,
    pub y: u32
}

#[odra::odra_type]
pub enum Shape {
    Dot(Point),
    Line { from: Point, to: Point },
    Empty
}

#[odra::module]
pub struct Plain {
    v: odra::prelude::Var<u32>
}

#[odra::module]
impl Plain {
    pub fn set(&mut self, v: u32) {
        self.v.set(v);
    }

    pub fn get(&self) -> u32 {
        self.v.get_or_default()
    }
}

#[odra::module(name = "Canvas", version = "1.0.0")]
pub struct Canvas {
    point: odra::prelude::Var<Point>,
    shapes: odra::prelude::Mapping<u32, Shape>,
    plain: odra::prelude::SubModule<Plain>
}

#[odra::module]
impl Canvas {
    pub fn init(&mut self, point: Point) {
        self.point.set(point);
    }

    #[odra(payable, non_reentrant)]
    pub fn move_to(&mut self, to: Point) -> Point {
        self.point.set(to.clone());
        to
    }

    pub fn add(&mut self, id: u32, shape: Shape) {
        self.shapes.set(&id, shape);
        self.plain.set(id);
    }

    pub fn shapes(&self, ids: odra::prelude::Vec<u32>) -> odra::prelude::Vec<Shape> {
        ids.iter().filter_map(|id| self.shapes.get(id)).collect()
    }
}

fn main() {}
