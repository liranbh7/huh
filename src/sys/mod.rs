//! Operating-system helpers shared by the resolvers: /proc parsing, user
//! and group names, running external tools, and the few libc calls `std`
//! does not expose.

pub mod exec;
pub mod libc;
pub mod procfs;
pub mod sockets;
pub mod users;
