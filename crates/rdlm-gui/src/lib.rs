//! Desktop GUI — planned for the next milestone (egui/eframe).
//!
//! Plan:
//! - add-download dialog (link, name, folder, start-now)
//! - home list with progress/speed/status
//! - queue management (named queues + schedules), settings page
//!
//! Engine access runs on a shared tokio runtime; egui redraws from engine
//! events (broadcast channel).
