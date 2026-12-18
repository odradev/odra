//! A tuple field is read and written by position, so it cannot be behind a cfg.
#[odra::odra_type]
pub enum Shape {
    Dot,
    Circle(#[cfg(true)] u32)
}

fn main() {}
