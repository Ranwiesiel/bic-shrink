pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod image;
pub mod output;
pub mod policy;
pub mod probe;
pub mod search;

pub use policy::{
    classify, is_graphic_like, policy_for, policy_lower, Class, Policy, Rgb8Image, Subsampling,
};
