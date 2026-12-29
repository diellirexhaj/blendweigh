//! Says what takes up the space in a .blend file, without Blender. Only reads.
#![forbid(unsafe_code)]

pub mod advice;
mod blocks;
pub mod budget;
pub mod diff;
pub mod dna;
pub mod folder;
pub mod kinds;
mod links;
pub mod map;
pub mod media;
mod parts;
pub mod source;
pub mod text;
pub mod weigh;

pub use source::{Input, Packing, Watch, compressed_size};
pub use weigh::{Found, Item, Linked, Packed, Part, Report, State, weigh, weigh_input, weigh_watched};
