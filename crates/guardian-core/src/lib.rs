//! Policy, stored data and security advisories. No network and no clock: callers pass the time in.

pub mod advisory;
pub mod hold;
pub mod policy;
pub mod store;

pub use advisory::Advisory;
pub use policy::{Date, Policy, Reason, Verdict};
pub use store::Store;

pub const DAY: i64 = 86_400;
