//! DoomVouch engine: runs fault scenarios against a target API and
//! records the evidence. Claim extraction and verdicts are not here
//! yet, they land on top of the evidence this records.

pub mod evidence;
pub mod scenarios;
