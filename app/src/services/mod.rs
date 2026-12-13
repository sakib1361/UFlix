//! App services: the torrent session, keep-awake, updates, downloads, the Linux menu entry.

#[cfg(target_os = "linux")]
pub mod desktop_entry;
pub mod keep_awake;
pub mod torrents;
pub mod updater;
