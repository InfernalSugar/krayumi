//! The native app's window: on Wayland (Linux, [`wayland`]) and on Win32 (Windows,
//! [`win32`]), with one API. What follows is how the Wayland window works; the Windows
//! one's notes are in its module.
//!
//! - **Size and scale:** the compositor's size, rendered at the output's real pixel density
//!   (fractional scales through `wp_fractional_scale_v1` + `wp_viewporter`).
//! - **Frames:** GPU images (dmabufs) in a ring of three, each reused only once the
//!   compositor has let it go.
//! - **Pacing:** a frame is drawn when the compositor asks (frame callbacks), so the window
//!   runs at the monitor's rate, whatever it is.
//! - **Presentation feedback** says when each frame reached the screen and the refresh of
//!   the output it reached, so the window follows the monitor it's on.
//!
//! ```no_run
//! # use krayumi_gpu::Gpu; use krayumi_window::Window;
//! let gpu = Gpu::new()?;
//! let mut win = Window::new(&gpu, "Krayumi")?;
//! while win.is_open() {
//!     if !win.wants_frame() {
//!         win.wait()?; // until the compositor wants a frame (or something else happens)
//!     }
//!     if win.wants_frame() {
//!         let img = win.acquire(&gpu)?;
//!         gpu.clear(img, [1.0, 1.0, 1.0, 1.0])?;
//!         win.present()?;
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod clock;
pub mod input;
pub mod memory;
pub mod pace;

pub use input::*;

#[cfg(target_os = "linux")]
pub mod wayland;
#[cfg(target_os = "linux")]
pub use wayland::*;

#[cfg(windows)]
pub mod win32;
#[cfg(windows)]
mod win32_drag;
#[cfg(windows)]
mod win32_wintab;
#[cfg(windows)]
pub use win32::*;
