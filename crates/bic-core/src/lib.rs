pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod exec;
pub mod image;
pub mod output;
pub mod pdf;
pub mod policy;
pub mod probe;
pub mod report;
pub mod search;

pub use policy::{
    classify, is_graphic_like, policy_for, policy_lower, Class, Policy, Rgb8Image, Subsampling,
};
pub use report::{FileReport, JobReport, Params, PolicyChoice, Status, Warning, SCHEMA};
