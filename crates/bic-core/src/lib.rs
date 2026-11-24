pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod policy;
pub mod probe;

pub use policy::Class;
