//! Cross-platform child API re-export for the Windows Job Object backend.

pub use crate::platform::windows::ChildKill;
pub use crate::platform::windows::{Child, ChildStderr, ChildStdin, ChildStdout};
