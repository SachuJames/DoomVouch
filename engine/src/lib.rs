//! DoomVouch engine: runs fault scenarios against a target API and
//! records the evidence. Claim extraction and verdicts sit on top of the evidence
//! this records.

pub mod claim;
pub mod eval;
pub mod evidence;
pub mod provider;
pub mod recovery;
pub mod report;
pub mod scenarios;
