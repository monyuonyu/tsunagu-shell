//! Linux（GNOME の Wayland）の部品。外のライブラリは使わず、D-Bus・PipeWire・PulseAudio・X11・IBus と直接話す
pub mod circuit;
pub mod dbus;
pub mod face;
pub mod flow;
pub mod h264;
pub mod ime;
pub mod mutter;
pub mod notice;
pub mod nvenc;
#[cfg(not(feature = "demo"))]
pub(crate) mod os;
pub mod pulse;
pub(crate) mod ui;
pub mod uncircuit;
pub mod x;
