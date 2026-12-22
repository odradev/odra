//! The contract schema of a split build, written into the wasm by cargo-odra after the split.
//!
//! In a split build (the `odra_split_build` cfg, odra#953) the whole crate is built into one wasm
//! and cargo-odra cuts one wasm per contract out of it, so `call()` cannot embed its contract's
//! schema file: the data segment is shared, and every contract's schema would end up in every
//! wasm. Instead this module reserves a zero-filled buffer in `.bss` and describes it in a slot in
//! `.data`, laid out for wasm32 as:
//!
//! - bytes 0..16: the magic `ODRA_SCHEMA_SLOT`,
//! - bytes 16..20: the layout version, [SLOT_VERSION],
//! - bytes 20..24: the address of the buffer,
//! - bytes 24..28: the capacity of the buffer in bytes,
//! - bytes 28..32: the length of the schema, `0` when there is none.
//!
//! All integers are little-endian `u32`. After the split, cargo-odra finds the slot by its magic,
//! and appends two active data segments: the schema bytes at the buffer's address, and the
//! schema's length at byte 28 of the slot. The host applies data segments in order when it
//! instantiates the module, so the appended ones overwrite the zeros; no code or existing segment
//! changes.
//!
//! The buffer has to be reserved by the build: it lies below `__heap_base`, which the allocator
//! never hands out. A schema written at or after `__heap_base`, or in a page added after the
//! initial memory, is overwritten by the allocations `call()` makes before it copies the schema
//! into the contract's named keys (measured on the Casper VM, see odra#953).
//!
//! The capacity is fixed at compile time by the `ODRA_SCHEMA_CAPACITY` environment variable
//! (bytes, decimal); cargo-odra sets it to fit the largest schema of the project, and refuses to
//! write a schema that does not fit. Without the variable the capacity is [DEFAULT_CAPACITY].
//!
//! A build that never calls [injected_schema] (any build without `odra_split_build`) does not
//! reference the slot, so neither the slot nor the buffer ends up in its wasm.

use core::ptr::{addr_of, read_volatile};

/// The capacity of the schema buffer when `ODRA_SCHEMA_CAPACITY` is not set: 64 KiB.
pub const DEFAULT_CAPACITY: usize = 64 * 1024;

/// The capacity of the schema buffer in bytes.
pub const CAPACITY: usize = parse_capacity(option_env!("ODRA_SCHEMA_CAPACITY"));

/// The bytes the slot starts with, which cargo-odra looks for in the data segments.
pub const SLOT_MAGIC: [u8; 16] = *b"ODRA_SCHEMA_SLOT";

/// The version of the slot layout described in the module documentation.
pub const SLOT_VERSION: u32 = 1;

/// The slot describing the schema buffer; see the module documentation for its layout.
#[repr(C)]
struct SchemaSlot {
    magic: [u8; 16],
    version: u32,
    buffer: *const u8,
    capacity: u32,
    len: u32
}

// The slot is only read (volatile) from the contract; the raw pointer is just an address.
unsafe impl Sync for SchemaSlot {}

static mut SCHEMA_BUFFER: [u8; CAPACITY] = [0; CAPACITY];

static mut SCHEMA_SLOT: SchemaSlot = SchemaSlot {
    magic: SLOT_MAGIC,
    version: SLOT_VERSION,
    buffer: addr_of!(SCHEMA_BUFFER) as *const u8,
    capacity: CAPACITY as u32,
    len: 0
};

/// The contract schema cargo-odra wrote into this wasm after the split, if any.
///
/// The slot is read with volatile reads: to the compiler the slot is a constant with length `0`
/// and the buffer is all zeros, so plain reads would be folded away and the written schema never
/// seen. Returns `None` when no schema was written, or when the slot does not describe valid UTF-8
/// within the buffer.
pub fn injected_schema() -> Option<&'static str> {
    // SAFETY: the slot is a static of this module, only ever read here; the length is checked
    // against the capacity before the buffer is read, and the buffer lives as long as the module.
    unsafe {
        let slot = addr_of!(SCHEMA_SLOT);
        let buffer = read_volatile(addr_of!((*slot).buffer));
        let capacity = read_volatile(addr_of!((*slot).capacity));
        let len = read_volatile(addr_of!((*slot).len));
        if len == 0 || len > capacity {
            return None;
        }
        let bytes = core::slice::from_raw_parts(buffer, len as usize);
        core::str::from_utf8(bytes).ok()
    }
}

/// Parses `ODRA_SCHEMA_CAPACITY` (decimal bytes) at compile time.
const fn parse_capacity(value: Option<&str>) -> usize {
    let digits = match value {
        None => return DEFAULT_CAPACITY,
        Some(value) => value.as_bytes()
    };
    assert!(
        !digits.is_empty(),
        "ODRA_SCHEMA_CAPACITY must be a number of bytes"
    );
    let mut capacity: usize = 0;
    let mut i = 0;
    while i < digits.len() {
        let digit = digits[i];
        assert!(
            digit.is_ascii_digit(),
            "ODRA_SCHEMA_CAPACITY must be a number of bytes"
        );
        capacity = capacity * 10 + (digit - b'0') as usize;
        i += 1;
    }
    assert!(
        capacity <= u32::MAX as usize,
        "ODRA_SCHEMA_CAPACITY does not fit in 32 bits"
    );
    capacity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_defaults_to_64_kib_and_parses_decimal_bytes() {
        assert_eq!(parse_capacity(None), 65536);
        assert_eq!(parse_capacity(Some("12288")), 12288);
        assert_eq!(parse_capacity(Some("0")), 0);
    }

    #[test]
    fn no_schema_is_written_by_default() {
        assert_eq!(injected_schema(), None);
    }
}
