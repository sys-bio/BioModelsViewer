//! BioModels Viewer: search the curated BioModels and look at a model's
//! statistics, interaction network, Antimony and SBML. The page is `app`; the `model_stats` tool
//! (src/bin) shares `stats` with it.

pub mod analytics;
pub mod antimony;
pub mod app;
pub mod cache;
pub mod derive;
pub mod network;
pub mod network_view;
pub mod search;
pub mod stats;
pub mod transform;
